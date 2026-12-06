//! A player's thread: builds its pipeline, applies the handle's commands (play, pause, seek,
//! loudness, frame size, where the sound goes), follows the bus (first frame, end, looping,
//! latency, a call refusing the sound, errors) and lets the pipeline go. Choosing and swapping
//! the sound's sink is `sound_output.rs`'s; this thread decides when, and seeks after.

use std::sync::{Arc, Mutex, PoisonError, mpsc};

use gstreamer as gst;
use gstreamer::prelude::*;

use super::super::pipeline::{self, Graph, Mode, UNSUPPORTED, frame_caps};
use super::super::sound_output::SoundOutputs;
use super::super::source::ByteSource;
use super::super::{Changed, FrameSink, PlaybackFailure, PlayerSetup, PlayerState, fitted_frame};
use super::{Command, Shared, failure_of, init};

/// A player's thread.
pub(super) struct Worker {
    pub(super) setup: PlayerSetup,
    pub(super) shared: Arc<Mutex<Shared>>,
    pub(super) changed: Changed,
    pub(super) inbox: mpsc::Receiver<Command>,
    pub(super) outputs: SoundOutputs,
}

/// One seek waiting for the pipeline or currently in flight.
#[derive(Clone, Copy)]
struct PendingSeek {
    position_ms: u64,
    /// `Shared::seek_seq` when the interface asked for this seek; none for internal seeks
    /// (looping, reroute, replay from end).
    seq: Option<u64>,
}

/// What the thread is steering the pipeline towards.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one of the player's independent conditions"
)]
struct Steering {
    playing: bool,
    looping: bool,
    muted: bool,
    volume: f32,
    /// A seek waiting for the first frame or for an in-flight seek to finish.
    pending_seek: Option<PendingSeek>,
    /// The seek currently flushing/prerolling on the pipeline, awaiting `AsyncDone`.
    in_flight_seek: Option<PendingSeek>,
    /// The pipeline has its first frame.
    ready: bool,
    /// The state last asked of the pipeline.
    asked: gst::State,
    ended: bool,
    /// The sound should move once the first frame is in.
    reroute: bool,
}

impl Worker {
    pub(super) fn run(self, bytes: Arc<dyn ByteSource>, sink: Option<Arc<dyn FrameSink>>) {
        let outputs = Some(self.outputs.clone());
        let built = init()
            .and_then(|()| pipeline::build(bytes, Mode::Play, self.setup.frame_px, sink, outputs));
        let graph = match built {
            Ok(graph) => graph,
            Err(failure) => {
                self.set_state(PlayerState::Failed(failure));
                return;
            }
        };
        let Some(bus) = graph.pipeline.bus() else {
            self.set_state(PlayerState::Failed(PlaybackFailure::Unavailable));
            return;
        };
        self.lock().pipeline = Some(graph.pipeline.clone());
        let mut steering = Steering {
            playing: self.setup.playing,
            looping: self.setup.looping,
            muted: self.setup.muted,
            volume: self.setup.volume,
            pending_seek: (self.setup.start_ms > 0).then_some(PendingSeek {
                position_ms: self.setup.start_ms,
                seq: Some(0),
            }),
            in_flight_seek: None,
            ready: false,
            ended: false,
            asked: gst::State::Paused,
            reroute: false,
        };
        set_loudness(&graph, &steering);
        if graph.pipeline.set_state(gst::State::Paused).is_err() {
            self.set_state(PlayerState::Failed(PlaybackFailure::Broken));
        }
        'running: loop {
            if !self.commands(&graph, &mut steering) {
                break 'running;
            }
            let Some(message) = bus.timed_pop(gst::ClockTime::NONE) else {
                continue;
            };
            if !self.message(&graph, &mut steering, &message) {
                break 'running;
            }
        }
        if let Some(relay) = graph
            .relay
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            relay.close();
        }
        let _ = graph.pipeline.set_state(gst::State::Null);
        self.lock().pipeline = None;
        drop(graph);
        super::super::memory::return_freed_memory();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_state(&self, state: PlayerState) {
        let changed = {
            let mut shared = self.lock();
            let changed = shared.state != state;
            shared.state = state;
            changed
        };
        if changed {
            (self.changed)();
        }
    }

    /// Applies the queued commands; false once asked to stop.
    fn commands(&self, graph: &Graph, steering: &mut Steering) -> bool {
        // Seeks come fast from a dragged seek bar: only the last of a batch is made.
        let mut seek_to = None;
        let mut replay_from_start = false;
        while let Ok(command) = self.inbox.try_recv() {
            match command {
                Command::Stop => return false,
                Command::Play => {
                    steering.playing = true;
                    if steering.ended {
                        steering.ended = false;
                        replay_from_start = true;
                    }
                }
                Command::Pause => steering.playing = false,
                Command::Seek(position_ms, seq) => {
                    seek_to = Some(PendingSeek {
                        position_ms,
                        seq: Some(seq),
                    });
                }
                Command::Looping(looping) => steering.looping = looping,
                Command::Muted(muted) => {
                    steering.muted = muted;
                    set_loudness(graph, steering);
                    // A muted player stayed out of the call; heard again, it may belong there.
                    if !muted {
                        steering.reroute = true;
                    }
                }
                Command::Volume(volume) => {
                    steering.volume = volume;
                    set_loudness(graph, steering);
                }
                Command::FrameBox(box_px) => refit(graph, box_px),
                Command::Reroute => steering.reroute = true,
            }
        }
        // Only replay from 0 on Play-after-EOS when no explicit seek is queued or in flight.
        if seek_to.is_none()
            && replay_from_start
            && steering.pending_seek.is_none()
            && steering.in_flight_seek.is_none()
        {
            let mut shared = self.lock();
            if !shared.seeking {
                shared.position_ms = 0;
            }
            drop(shared);
            seek_to = Some(PendingSeek {
                position_ms: 0,
                seq: None,
            });
        }
        if steering.reroute
            && steering.ready
            && steering.in_flight_seek.is_none()
            && !self.reroute(graph, steering)
        {
            return false;
        }
        if let Some(target) = seek_to {
            // Let an in-flight accurate seek finish and show its frame before starting the newest
            // drag target, so dragging updates smoothly instead of aborting every decode.
            if steering.ready && steering.in_flight_seek.is_none() {
                self.start_seek(graph, steering, target);
            } else {
                steering.pending_seek = Some(target);
            }
        }
        self.steer(graph, steering);
        true
    }

    /// Starts `target` on `graph`, or clears its in-flight flag when the pipeline refused.
    fn start_seek(&self, graph: &Graph, steering: &mut Steering, target: PendingSeek) {
        steering.ended = false;
        if seek(graph, target.position_ms) {
            steering.in_flight_seek = Some(target);
        } else {
            self.finish_seek(target.seq);
        }
    }

    /// Marks `seq` complete once no newer seek has superseded it.
    fn finish_seek(&self, seq: Option<u64>) {
        let Some(seq) = seq else {
            return;
        };
        let mut shared = self.lock();
        if shared.seek_seq == seq {
            shared.seeking = false;
        }
    }

    /// Puts the pipeline in the state the interface asked for, once it can.
    fn steer(&self, graph: &Graph, steering: &mut Steering) {
        if !steering.ready || steering.ended {
            return;
        }
        let target = if steering.playing {
            gst::State::Playing
        } else {
            gst::State::Paused
        };
        if steering.asked == target {
            return;
        }
        steering.asked = target;
        if graph.pipeline.set_state(target).is_err() {
            self.set_state(PlayerState::Failed(PlaybackFailure::Unavailable));
        }
    }

    /// Follows one bus message; false once the player can't go on.
    fn message(&self, graph: &Graph, steering: &mut Steering, message: &gst::Message) -> bool {
        match message.view() {
            gst::MessageView::Error(error) => {
                log::info!("A media player failed");
                self.set_state(PlayerState::Failed(failure_of(error)));
                return false;
            }
            gst::MessageView::Application(application) => {
                let unsupported = application
                    .structure()
                    .is_some_and(|structure| structure.name() == UNSUPPORTED);
                if unsupported {
                    self.set_state(PlayerState::Failed(PlaybackFailure::Unsupported));
                    return false;
                }
            }
            gst::MessageView::AsyncDone(_) => {
                self.learn_duration(graph);
                let finished = steering.in_flight_seek.take();
                if !steering.ready {
                    steering.ready = true;
                }
                if !steering.playing && !steering.ended {
                    self.set_state(PlayerState::Paused);
                }
                if let Some(next) = steering.pending_seek.take() {
                    self.start_seek(graph, steering, next);
                } else if let Some(done) = finished {
                    self.finish_seek(done.seq);
                }
                if steering.in_flight_seek.is_none()
                    && steering.reroute
                    && !self.reroute(graph, steering)
                {
                    return false;
                }
                self.steer(graph, steering);
            }
            // A call couldn't take the sound: it goes back to the player's own device.
            gst::MessageView::Element(_) if papo_call::call_sink_refused(message) => {
                self.refused(graph, message);
                steering.reroute = true;
                if steering.ready
                    && steering.in_flight_seek.is_none()
                    && !self.reroute(graph, steering)
                {
                    return false;
                }
            }
            // A sink's latency changed (the sound moved, or the call it goes into changed its
            // own): the frames wait for the sound by the new amount. GStreamer leaves this to
            // the application.
            gst::MessageView::Latency(_) => {
                let _ = graph.pipeline.recalculate_latency();
            }
            gst::MessageView::DurationChanged(_) => self.learn_duration(graph),
            gst::MessageView::StateChanged(change)
                if change.src() == Some(graph.pipeline.upcast_ref()) =>
            {
                match change.current() {
                    gst::State::Playing => self.set_state(PlayerState::Playing),
                    gst::State::Paused if steering.ready && !steering.ended => {
                        self.set_state(PlayerState::Paused);
                    }
                    _ => {}
                }
            }
            gst::MessageView::Eos(_) => {
                let finished = steering.in_flight_seek.take();
                if let Some(next) = steering.pending_seek.take() {
                    self.start_seek(graph, steering, next);
                } else {
                    if let Some(done) = finished {
                        self.finish_seek(done.seq);
                    }
                    if steering.looping {
                        self.start_seek(
                            graph,
                            steering,
                            PendingSeek {
                                position_ms: 0,
                                seq: None,
                            },
                        );
                    } else {
                        steering.ended = true;
                        steering.playing = false;
                        {
                            let mut shared = self.lock();
                            let end = shared.duration_ms.unwrap_or(shared.position_ms);
                            shared.position_ms = end;
                            shared.seeking = false;
                        }
                        steering.asked = gst::State::Paused;
                        let _ = graph.pipeline.set_state(gst::State::Paused);
                        self.set_state(PlayerState::Ended);
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// Moves the sound to where it should go now, if it isn't there; false once the player
    /// can't go on. Before the first frame the pipeline can't seek, so it waits for it. Until a
    /// sound stream appears the move stays asked for: one whose sink was chosen just before the
    /// change is moved once it is in place. A muted player isn't moved into a call
    /// (`SoundOutputs::route_from`), so calls starting and ending cost muted autoplays nothing.
    fn reroute(&self, graph: &Graph, steering: &mut Steering) -> bool {
        let muted = steering.muted;
        let mut sound = graph.sound.lock().unwrap_or_else(PoisonError::into_inner);
        steering.reroute = sound.is_empty();
        let indices: Vec<usize> = sound
            .iter()
            .enumerate()
            .filter_map(|(i, o)| (o.route != self.outputs.route_from(o.route, muted)).then_some(i))
            .collect();
        if indices.is_empty() {
            return true;
        }
        // Build replacements before querying position and stopping the old sink.
        let Ok(replacements) = (0..indices.len())
            .map(|_| self.outputs.sink(muted))
            .collect::<Result<Vec<_>, _>>()
        else {
            drop(sound);
            log::info!("A media player lost its sound output");
            self.set_state(PlayerState::Failed(PlaybackFailure::Unavailable));
            return false;
        };
        // Sample exact nanosecond position before stopping the old sink and advance by the
        // elapsed clock time until the old sink reached Null while playing.
        let playing = graph.pipeline.current_state() == gst::State::Playing;
        let position = graph.pipeline.query_position::<gst::ClockTime>();
        let before_stop = gst::SystemClock::obtain().time();
        let mut stopped_at = before_stop;
        let moved: Result<(), PlaybackFailure> = indices
            .into_iter()
            .zip(replacements)
            .try_for_each(|(i, (route, sink))| {
                let at = sound[i].replace(&graph.pipeline, route, sink)?;
                stopped_at = stopped_at.max(at);
                Ok(())
            });
        drop(sound);
        if moved.is_err() {
            log::info!("A media player lost its sound output");
            self.set_state(PlayerState::Failed(PlaybackFailure::Unavailable));
            return false;
        }
        let fallback = gst::ClockTime::from_mseconds(self.lock().position_ms);
        let mut cut = position.unwrap_or(fallback);
        if playing && position.is_some() {
            cut += stopped_at.saturating_sub(before_stop);
            if let Some(duration) = graph.pipeline.query_duration::<gst::ClockTime>() {
                cut = cut.min(duration);
            }
        }
        // The old sink's stop left the sound's branch stopped; a seek starts it again. At its
        // end, the next play seeks to the start anyway.
        if !steering.ended {
            if !seek_time(graph, cut) {
                log::info!("A media player lost its sound output");
                self.set_state(PlayerState::Failed(PlaybackFailure::Unavailable));
                return false;
            }
            steering.in_flight_seek = Some(PendingSeek {
                position_ms: cut.mseconds(),
                seq: None,
            });
        }
        true
    }

    /// Marks the call whose sink posted `message` as refusing this player's sound.
    fn refused(&self, graph: &Graph, message: &gst::Message) {
        let sound = graph.sound.lock().unwrap_or_else(PoisonError::into_inner);
        let refusing = sound.iter().find(|output| {
            message
                .src()
                .is_some_and(|source| source.has_as_ancestor(&output.sink))
        });
        if let Some(output) = refusing {
            self.outputs.refuse(output.route);
        }
    }

    fn learn_duration(&self, graph: &Graph) {
        let duration_ms = graph
            .pipeline
            .query_duration::<gst::ClockTime>()
            .map(gst::ClockTime::mseconds);
        let changed = {
            let mut shared = self.lock();
            let changed = duration_ms.is_some() && shared.duration_ms != duration_ms;
            if changed {
                shared.duration_ms = duration_ms;
            }
            changed
        };
        if changed {
            (self.changed)();
        }
    }
}

/// Moves `graph` to `position_ms`; false when the pipeline refused.
fn seek(graph: &Graph, position_ms: u64) -> bool {
    seek_time(graph, gst::ClockTime::from_mseconds(position_ms))
}

/// Moves `graph` to exact `position`; false when the pipeline refused.
fn seek_time(graph: &Graph, position: gst::ClockTime) -> bool {
    let flags = gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE;
    graph.pipeline.seek_simple(flags, position).is_ok()
}

/// The sound as `steering` says.
fn set_loudness(graph: &Graph, steering: &Steering) {
    graph
        .loudness
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .set(steering.muted, steering.volume);
}

/// A pipeline's frames fitted into `box_px` from now on; nothing before its video appeared.
fn refit(graph: &Graph, box_px: [u32; 2]) {
    let Some(source) = *graph
        .video_px
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
    else {
        return;
    };
    if let Some(filter) = graph
        .frame_caps
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
    {
        filter.set_property("caps", frame_caps(Some(fitted_frame(source, box_px))));
    }
}
