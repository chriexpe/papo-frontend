//! Papo's own playback entering a call: each player's input on the call's mixer, and the sink
//! that feeds it from the player's pipeline. Which call takes the sound, and when players move,
//! is `local_playback.rs`'s.
//!
//! The two pipelines share the system clock but not their running times, so no timestamp
//! crosses: the sink plays each buffer on the player's clock, as its own audio device would, and
//! the input stamps it with the call's running time at that moment, less how late the sink got
//! it (a stalled player), so late sound keeps its place and the mixer drops what is overdue, as
//! a device's sink would. The call mixes as soon as
//! every input has sound, so it is always about one mixer period past its present (measured):
//! sound can't be slipped in for an earlier moment, and anything stamped earlier is dropped.
//! Each new run of sound is stamped one period ahead and plays the call's latency later; the
//! sink takes that much ahead of the player's frames (its render delay) so they stay together.
//! Within a run the buffers are stamped back to back, so none overlaps or leaves a gap; a run
//! ends only when sound comes late (a pause, a seek). When the call's latency grows, the sink
//! hands a little sound over early and then waits as long, so the run goes on and stays with
//! the frames. When it falls, the run goes on too and its sound stays that much behind the
//! frames until the next run: dropping sound to catch up would be heard.
//!
//! An input is opened by its player's first sound and closed with its sink, or with the call.
//! When one can't be opened while the call runs, the sink says so once, on its player's bus
//! ([`REFUSED`]), so the player can take its sound back to its own device; the call goes on.
//! A call that is stopping refuses quietly: it tells its players itself.
//! A quiet input never holds the call back: it declares no latency of its own and no limit on
//! how long the mixer may wait (a limit below the mixer's latency stops the call's sound;
//! measured), so the mixer plays on without it. Its queue is bounded and drops its oldest sound,
//! so neither pipeline ever waits on the other.

use crate::{
    diagnostics,
    mic::pcm_caps,
    pipeline::{Branch, MediaResult, RequestedPad, element, filter},
};
use gst_app::AppSrc;
use gstreamer as gst;
use gstreamer_app as gst_app;
use gstreamer_base::prelude::*;
use papo_sdk::MediaFatalError;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

/// The call mixer's output period (`audiomixer`'s default), which it can be past its present.
const MIXER_PERIOD: gst::ClockTime = gst::ClockTime::from_mseconds(10);

/// How much later than the end of the one before it a buffer may come and still follow it
/// directly. Later means a pause or a seek: the sound starts a new run.
const RUN_TOLERANCE: gst::ClockTime = gst::ClockTime::from_mseconds(20);

/// The bytes in one second of the call's format (`pcm_caps`: 48 kHz, two 16-bit channels), to
/// time a buffer that comes without a length.
const BYTES_PER_SECOND: u64 = 48_000 * 2 * 2;

/// The most sound an input holds for the mixer: one second.
const INPUT_QUEUE_BYTES: u64 = BYTES_PER_SECOND;

/// The name of the element message a call's sink posts, once, when the call couldn't take its
/// sound.
pub(crate) const REFUSED: &str = "papo-call-sink-refused";

/// Why a call took no input.
#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    /// The call is stopping.
    Closed,
    /// The input couldn't be built or linked into the mixer.
    Failed,
}

/// The players' inputs on one call's mixer.
pub(crate) struct CallInputs {
    /// The call's latency in nanoseconds, as last worked out by its engine.
    latency_ns: AtomicU64,
    state: Mutex<InputsState>,
}

struct InputsState {
    /// The call's graph and mixer, until the call closes its inputs.
    graph: Option<(gst::Pipeline, gst::Element)>,
    /// Each open input's source, on its way into the mixer.
    open: HashMap<u64, Branch>,
    next: u64,
}

impl CallInputs {
    pub fn new(graph: &gst::Pipeline, mixer: &gst::Element) -> Arc<Self> {
        Arc::new(Self {
            latency_ns: AtomicU64::new(0),
            state: Mutex::new(InputsState {
                graph: Some((graph.clone(), mixer.clone())),
                open: HashMap::new(),
                next: 0,
            }),
        })
    }

    /// Records the call's latency: what each sink takes ahead from now on.
    pub fn set_latency(&self, latency: gst::ClockTime) {
        self.latency_ns.store(latency.nseconds(), Ordering::Relaxed);
    }

    /// How far ahead of its player's frames a sink takes sound: the call's latency and the
    /// period a new run is stamped ahead.
    fn render_delay(&self) -> gst::ClockTime {
        gst::ClockTime::from_nseconds(self.latency_ns.load(Ordering::Relaxed)) + MIXER_PERIOD
    }

    /// Whether the call still takes new sound.
    pub fn is_open(&self) -> bool {
        self.lock().graph.is_some()
    }

    /// Closes every input and takes no new one: the call is ending.
    pub fn close(&self) {
        let closed = {
            let mut state = self.lock();
            state.graph = None;
            std::mem::take(&mut state.open)
        };
        // Outside the lock: stopping an input waits for its streaming thread.
        drop(closed);
    }

    /// A new input on the mixer.
    ///
    /// # Errors
    /// The call closed its inputs, or the input can't be built or linked.
    fn open_input(&self) -> Result<(u64, AppSrc), Refusal> {
        let mut state = self.lock();
        let (graph, mixer) = state.graph.clone().ok_or(Refusal::Closed)?;
        let source = input_source();
        let target = RequestedPad::new(&mixer, "sink_%u").map_err(|_| Refusal::Failed)?;
        let branch = Branch::attach(&graph, vec![source.clone().upcast()], None, Some(target))
            .map_err(|_| Refusal::Failed)?;
        let key = state.next;
        state.next += 1;
        state.open.insert(key, branch);
        Ok((key, source))
    }

    fn close_input(&self, key: u64) {
        let closed = self.lock().open.remove(&key);
        drop(closed);
    }

    fn lock(&self) -> MutexGuard<'_, InputsState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A live source of the call's format that declares no latency and no limit, and drops its
/// oldest sound when full.
fn input_source() -> AppSrc {
    AppSrc::builder()
        .caps(&pcm_caps())
        .format(gst::Format::Time)
        .is_live(true)
        .do_timestamp(false)
        .min_latency(0)
        .max_latency(-1)
        .max_bytes(INPUT_QUEUE_BYTES)
        .block(false)
        .leaky_type(gst_app::AppLeakyType::Downstream)
        .build()
}

/// The sink a player's sound enters `inputs`' call through.
pub(crate) fn handoff_sink(inputs: Arc<CallInputs>) -> MediaResult<gst::Element> {
    let sink = gst_app::AppSink::builder()
        .sync(true)
        .enable_last_sample(false)
        .max_buffers(1)
        // As a device's sink: sound that comes too late for its run is dropped, so a stalled
        // player's sound comes back in time with its frames rather than behind them for good.
        .max_lateness(i64::try_from(RUN_TOLERANCE.nseconds()).unwrap_or(i64::MAX))
        .build();
    sink.set_render_delay(inputs.render_delay());
    let handoff = Mutex::new(Handoff {
        inputs,
        input: Input::Unopened,
        next: None,
    });
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Flushing)?;
                if let Some(buffer) = sample.buffer_owned() {
                    let late = lateness(sink, &sample);
                    handoff
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .deliver(sink, buffer, late);
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let chain = [
        element("audioconvert")?,
        element("audioresample")?,
        filter(&pcm_caps())?,
        sink.upcast(),
    ];
    let bin = gst::Bin::new();
    bin.add_many(&chain)
        .map_err(|_| MediaFatalError::Internal)?;
    gst::Element::link_many(&chain).map_err(|_| MediaFatalError::Internal)?;
    let inlet = chain[0]
        .static_pad("sink")
        .ok_or(MediaFatalError::Internal)?;
    let ghost = gst::GhostPad::with_target(&inlet).map_err(|_| MediaFatalError::Internal)?;
    bin.add_pad(&ghost).map_err(|_| MediaFatalError::Internal)?;
    Ok(bin.upcast())
}

/// One sink's side of its input.
struct Handoff {
    inputs: Arc<CallInputs>,
    input: Input,
    /// Where the buffer after the last one starts, in the call's running time.
    next: Option<gst::ClockTime>,
}

impl Handoff {
    /// Hands `buffer` to the call as it plays on the player's clock, `late` after its moment.
    fn deliver(&mut self, sink: &gst_app::AppSink, mut buffer: gst::Buffer, late: gst::ClockTime) {
        // The call's latency changed: the player takes its sound that much further ahead, and
        // its pipeline works its own latency out again.
        let delay = self.inputs.render_delay();
        if sink.render_delay() != delay {
            sink.set_render_delay(delay);
        }
        if matches!(self.input, Input::Unopened) {
            self.input = match self.inputs.open_input() {
                Ok((key, source)) => Input::Open(key, source),
                Err(refusal) => {
                    if refusal == Refusal::Failed {
                        diagnostics::playback_input_refused();
                        let refused =
                            gst::message::Element::builder(gst::Structure::new_empty(REFUSED))
                                .src(sink)
                                .build();
                        let _ = sink.post_message(refused);
                    }
                    Input::Refused
                }
            };
        }
        let Input::Open(_, source) = &self.input else {
            return;
        };
        let Some(now) = source.current_running_time() else {
            return;
        };
        let duration = buffer.duration().unwrap_or_else(|| {
            gst::ClockTime::from_nseconds(
                gst::ClockTime::SECOND.nseconds() * buffer.size() as u64 / BYTES_PER_SECOND,
            )
        });
        let (start, new_run) = next_start(now, late, self.next);
        self.next = Some(start + duration);
        let stamped = buffer.make_mut();
        stamped.set_pts(start);
        stamped.set_dts(gst::ClockTime::NONE);
        stamped.set_duration(duration);
        if new_run {
            stamped.set_flags(gst::BufferFlags::DISCONT);
        }
        // Refused only while the call stops: its sound ends anyway.
        let _ = source.push_buffer(buffer);
    }
}

/// A sink's input on the call's mixer.
enum Input {
    /// No sound came yet.
    Unopened,
    /// Open, by its key among the call's inputs.
    Open(u64, AppSrc),
    /// The call had closed its inputs, or one couldn't be built (said once, on the player's
    /// bus): the sink's sound goes nowhere until its player moves it, and nothing is tried
    /// again.
    Refused,
}

impl Drop for Handoff {
    fn drop(&mut self) {
        if let Input::Open(key, _) = self.input {
            self.inputs.close_input(key);
        }
    }
}

/// How long after its moment `sample` reached `sink`: a sink plays each buffer at its running
/// time plus the pipeline's latency less its render delay, and one that comes later at once.
fn lateness(sink: &gst_app::AppSink, sample: &gst::Sample) -> gst::ClockTime {
    let due = || {
        let pts = sample.buffer()?.pts()?;
        let segment = sample.segment()?.downcast_ref::<gst::ClockTime>()?;
        let running = segment.to_running_time(pts)?;
        // The binding leaves the base sink's latency off `AppSink`; it is one underneath.
        let latency = sink
            .dynamic_cast_ref::<gstreamer_base::BaseSink>()?
            .latency();
        Some((running + latency).saturating_sub(sink.render_delay()))
    };
    match (due(), sink.current_running_time()) {
        (Some(due), Some(now)) => now.saturating_sub(due),
        _ => gst::ClockTime::ZERO,
    }
}

/// Where a buffer handed over `now` (the call's running time), `late` after its moment, starts,
/// and whether it starts a new run: right after the one before it, unless that came too long
/// ago, else a mixer period ahead of its moment.
fn next_start(
    now: gst::ClockTime,
    late: gst::ClockTime,
    after_last: Option<gst::ClockTime>,
) -> (gst::ClockTime, bool) {
    let fresh = (now + MIXER_PERIOD).saturating_sub(late);
    match after_last {
        Some(next) if next + RUN_TOLERANCE >= fresh => (next, false),
        _ => (fresh, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> gst::ClockTime {
        gst::ClockTime::from_mseconds(value)
    }

    #[test]
    fn the_first_sound_starts_a_period_ahead_of_the_call() {
        assert_eq!(next_start(ms(1_000), ms(0), None), (ms(1_010), true));
    }

    #[test]
    fn sound_handed_over_on_time_follows_the_last_buffer_exactly() {
        // A little early or late on the player's thread: still back to back.
        assert_eq!(
            next_start(ms(1_018), ms(0), Some(ms(1_030))),
            (ms(1_030), false)
        );
        assert_eq!(
            next_start(ms(1_004), ms(0), Some(ms(1_030))),
            (ms(1_030), false)
        );
    }

    #[test]
    fn a_pause_or_seek_starts_a_new_run() {
        // The call went on without it.
        assert_eq!(
            next_start(ms(3_000), ms(0), Some(ms(1_030))),
            (ms(3_010), true)
        );
    }

    #[test]
    fn late_sound_starts_its_run_at_its_own_moment() {
        // After a 200 ms stall: stamped where it belonged, the overdue part is dropped.
        assert_eq!(
            next_start(ms(3_000), ms(40), Some(ms(2_800))),
            (ms(2_970), true)
        );
    }

    #[test]
    fn sound_handed_over_early_stays_in_its_run() {
        // The call's latency grew: the sink takes sound that much earlier, for a moment.
        assert_eq!(
            next_start(ms(900), ms(0), Some(ms(1_030))),
            (ms(1_030), false)
        );
    }

    #[test]
    fn a_closed_call_takes_no_new_input() {
        gst::init().unwrap();
        let graph = gst::Pipeline::new();
        let mixer = element("audiomixer").unwrap();
        graph.add(&mixer).unwrap();
        let inputs = CallInputs::new(&graph, &mixer);
        let (key, _) = inputs.open_input().unwrap();
        assert_eq!(mixer.num_sink_pads(), 1);
        inputs.close_input(key);
        assert_eq!(mixer.num_sink_pads(), 0);
        inputs.open_input().unwrap();
        inputs.close();
        assert_eq!(mixer.num_sink_pads(), 0);
        assert_eq!(inputs.open_input().err(), Some(Refusal::Closed));
    }

    /// Plays a tone into a sink for `inputs`' call for a moment: how many refusals its bus
    /// heard, and whether it still plays.
    fn refusals_while_playing(inputs: Arc<CallInputs>) -> (usize, bool) {
        let player = gst::Pipeline::new();
        let tone = element("audiotestsrc").unwrap();
        let sink = handoff_sink(inputs).unwrap();
        player.add_many([&tone, &sink]).unwrap();
        tone.link(&sink).unwrap();
        player.set_state(gst::State::Playing).unwrap();
        let bus = player.bus().unwrap();
        let mut refusals = 0;
        let until = std::time::Instant::now() + std::time::Duration::from_millis(300);
        while let Some(wait) = until.checked_duration_since(std::time::Instant::now()) {
            let wait = gst::ClockTime::from_nseconds(u64::try_from(wait.as_nanos()).unwrap());
            if let Some(message) = bus.timed_pop(wait) {
                assert!(!matches!(message.view(), gst::MessageView::Error(_)));
                refusals += usize::from(crate::call_sink_refused(&message));
            }
        }
        let playing = player.current_state() == gst::State::Playing;
        player.set_state(gst::State::Null).unwrap();
        (refusals, playing)
    }

    #[test]
    fn a_call_that_can_t_take_the_sound_says_so_once_and_the_player_plays_on() {
        gst::init().unwrap();
        let graph = gst::Pipeline::new();
        // No inputs to give: what a failed attach looks like.
        let not_a_mixer = element("fakesink").unwrap();
        graph.add(&not_a_mixer).unwrap();
        let inputs = CallInputs::new(&graph, &not_a_mixer);
        assert_eq!(refusals_while_playing(inputs), (1, true));
    }

    #[test]
    fn a_stopping_call_refuses_quietly() {
        gst::init().unwrap();
        let graph = gst::Pipeline::new();
        let mixer = element("audiomixer").unwrap();
        graph.add(&mixer).unwrap();
        let inputs = CallInputs::new(&graph, &mixer);
        inputs.close();
        assert_eq!(refusals_while_playing(inputs), (0, true));
    }

    #[test]
    fn a_sink_takes_sound_the_call_s_latency_ahead() {
        gst::init().unwrap();
        let graph = gst::Pipeline::new();
        let mixer = element("audiomixer").unwrap();
        graph.add(&mixer).unwrap();
        let inputs = CallInputs::new(&graph, &mixer);
        inputs.set_latency(ms(130));
        let bin = handoff_sink(Arc::clone(&inputs))
            .unwrap()
            .downcast::<gst::Bin>()
            .unwrap();
        let sink = bin
            .iterate_elements()
            .into_iter()
            .filter_map(Result::ok)
            .find(|element| element.is::<gst_app::AppSink>())
            .unwrap();
        let sink = sink.downcast::<gst_app::AppSink>().unwrap();
        assert_eq!(sink.render_delay(), ms(140));
    }
}
