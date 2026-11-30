//! Echo cancellation and noise suppression on what the microphone sends (`webrtcdsp`), and the
//! echo reference they cancel against (`webrtcechoprobe`). Where each sits is the microphone's
//! and the output's business (`mic.rs`, `receive_audio.rs`); this module builds and configures
//! them.
//!
//! The reference lives for the whole call, on the output after the output volume, so it is what
//! the call plays. The processor lives in each microphone capture and starts fresh when the
//! microphone opens, when the speaker changes and when a switch changes (it reads noise
//! suppression only when it starts; measured). In a call, a fresh one takes 11–36 dB off the
//! echo in the first half second after an unmute and 35 dB after that; after a speaker switch,
//! 33–41 dB from the start, where one kept through it let most of the echo through for 3 s. One
//! kept across a mute was measured only outside a call, where it let nearly all the echo through
//! for about 200 ms after unmute. Gain control, voice detection and the high-pass filter stay
//! off: measured so far, gain control raised quiet speech and the noise between words alike, and
//! nothing needs voice detection yet.

use crate::{
    diagnostics,
    pipeline::{MediaResult, element},
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::AudioProcessing;
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    thread::ThreadId,
};

/// Whether this GStreamer can run echo cancellation and noise suppression; a client leaves the
/// switches out when it can't. Call after [`crate::init_gstreamer`].
#[must_use]
pub fn audio_processing_available() -> bool {
    ["webrtcdsp", "webrtcechoprobe"]
        .iter()
        .all(|name| gst::ElementFactory::find(name).is_some())
}

/// The call's echo reference. Processors find it by name across the whole process, so each call
/// has its own: two calls overlap while one drains.
pub(crate) struct EchoReference {
    probe: gst::Element,
}

impl EchoReference {
    /// `None` when processing can't run here; the call then sends the microphone unprocessed.
    pub fn new() -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        if !audio_processing_available() {
            diagnostics::processing_unavailable();
            return None;
        }
        let name = format!(
            "papo-echo-reference-{}",
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let probe = gst::ElementFactory::make("webrtcechoprobe")
            .name(name)
            .build()
            .ok()?;
        align_with_playback(&probe)?;
        Some(Self { probe })
    }

    /// The element the output's sound passes through.
    pub fn probe(&self) -> gst::Element {
        self.probe.clone()
    }

    fn name(&self) -> String {
        self.probe.name().to_string()
    }
}

/// Makes the probe hand the processor what plays as the microphone captures, rather than what
/// plays later.
///
/// The probe pairs each captured frame with the sound that plays its own upstream latency after
/// it, taken from a latency query it makes when the graph's latency is set (gst-plugins-bad 1.28,
/// `gst_webrtc_echo_probe_src_event`). Upstream of the call's probe is the jitter buffer, about
/// 250 ms, so the reference ran 250 ms ahead of its echo and nothing was cancelled (measured). That
/// one query alone is answered with no upstream latency; the graph's own latency, which another
/// query sets, is untouched.
fn align_with_playback(probe: &gst::Element) -> Option<()> {
    // The probe queries upstream from inside its handling of the latency event, on the same
    // thread, before passing the event on: that thread is marked from the event's arrival until
    // it leaves, and only its latency query in between is answered. Recalculations can overlap
    // on different threads, so each thread has its own mark.
    let asking = Arc::new(Mutex::new(Vec::<ThreadId>::new()));
    let marked = Arc::clone(&asking);
    probe
        .static_pad("src")?
        .add_probe(gst::PadProbeType::EVENT_UPSTREAM, move |_, info| {
            if is_latency(info) {
                lock(&marked).push(std::thread::current().id());
            }
            gst::PadProbeReturn::Ok
        })?;
    let passed = Arc::clone(&asking);
    let sink = probe.static_pad("sink")?;
    sink.add_probe(gst::PadProbeType::EVENT_UPSTREAM, move |_, info| {
        if is_latency(info) {
            unmark(&passed);
        }
        gst::PadProbeReturn::Ok
    })?;
    sink.add_probe(
        gst::PadProbeType::QUERY_UPSTREAM | gst::PadProbeType::PULL,
        move |_, info| {
            let Some(gst::PadProbeData::Query(query)) = &mut info.data else {
                return gst::PadProbeReturn::Ok;
            };
            let gst::QueryViewMut::Latency(latency) = query.view_mut() else {
                return gst::PadProbeReturn::Ok;
            };
            if unmark(&asking) {
                let (live, _upstream, max) = latency.result();
                latency.set(live, gst::ClockTime::ZERO, max);
            }
            gst::PadProbeReturn::Ok
        },
    )?;
    Some(())
}

/// Removes this thread's mark; `true` if it had one.
fn unmark(marks: &Mutex<Vec<ThreadId>>) -> bool {
    let current = std::thread::current().id();
    let mut marks = lock(marks);
    let before = marks.len();
    marks.retain(|thread| *thread != current);
    marks.len() < before
}

fn is_latency(info: &gst::PadProbeInfo) -> bool {
    matches!(&info.data, Some(gst::PadProbeData::Event(event)) if event.type_() == gst::EventType::Latency)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What each microphone capture is built with: the call's reference and the person's switches.
pub(crate) struct Processing {
    reference: Option<String>,
    settings: AudioProcessing,
}

impl Processing {
    pub fn new(reference: Option<&EchoReference>, settings: AudioProcessing) -> Self {
        Self {
            reference: reference.map(EchoReference::name),
            settings,
        }
    }

    /// Records new switches; `true` if captures are now built differently. Without processing
    /// they never are.
    pub fn change(&mut self, settings: AudioProcessing) -> bool {
        let changed = self.settings != settings && self.reference.is_some();
        self.settings = settings;
        changed
    }

    /// Whether a capture's processor cancels echo.
    pub fn cancels_echo(&self) -> bool {
        self.reference.is_some() && self.settings.echo_cancellation
    }

    /// Stops processing for the rest of the call, after it failed: the microphone matters more.
    pub fn give_up(&mut self) {
        self.reference = None;
    }

    /// The processor for a new capture, or `None` when nothing is switched on or processing
    /// can't run: the capture then passes the microphone through as it is.
    pub fn processor(&self) -> MediaResult<Option<gst::Element>> {
        let Some(reference) = &self.reference else {
            return Ok(None);
        };
        let AudioProcessing {
            echo_cancellation,
            noise_suppression,
        } = self.settings;
        if !echo_cancellation && !noise_suppression {
            return Ok(None);
        }
        let processor = element("webrtcdsp")?;
        processor.set_property("probe", reference);
        processor.set_property("echo-cancel", echo_cancellation);
        processor.set_property("noise-suppression", noise_suppression);
        // The default, chosen by measurement: stronger levels take more noise from the pauses,
        // but what they do to speech is a matter of listening.
        processor.set_property_from_str("noise-suppression-level", "moderate");
        // On by default in `webrtcdsp`; nothing has shown they help yet.
        processor.set_property("gain-control", false);
        processor.set_property("high-pass-filter", false);
        Ok(Some(processor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn processing(echo_cancellation: bool, noise_suppression: bool) -> Processing {
        let reference = EchoReference::new().expect("webrtcdsp is installed");
        Processing::new(
            Some(&reference),
            AudioProcessing {
                echo_cancellation,
                noise_suppression,
            },
        )
    }

    #[test]
    fn each_call_has_its_own_reference() {
        gst::init().unwrap();
        let first = EchoReference::new().unwrap();
        let second = EchoReference::new().unwrap();
        assert_ne!(first.name(), second.name());
    }

    #[test]
    fn the_graph_still_hears_the_latency_upstream_of_the_reference() {
        gst::init().unwrap();
        let reference = EchoReference::new().unwrap();
        let source = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .build()
            .unwrap();
        let sink = gst::ElementFactory::make("fakesink").build().unwrap();
        let graph = gst::Pipeline::new();
        graph.add_many([&source, &reference.probe, &sink]).unwrap();
        gst::Element::link_many([&source, &reference.probe, &sink]).unwrap();
        graph.set_state(gst::State::Playing).unwrap();
        let _ = graph.state(gst::ClockTime::from_seconds(5));
        let probe_out = reference.probe.static_pad("src").unwrap();
        let source_latency = || {
            let mut query = gst::query::Latency::new();
            assert!(probe_out.query(&mut query));
            query.result().1
        };
        let before = source_latency();
        assert!(before > gst::ClockTime::ZERO);
        // What the reference's own query hears, seen after the rewrite.
        let heard = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&heard);
        reference.probe.static_pad("sink").unwrap().add_probe(
            gst::PadProbeType::QUERY_UPSTREAM | gst::PadProbeType::PULL,
            move |_, info| {
                if let Some(gst::PadProbeData::Query(query)) = &mut info.data
                    && let gst::QueryViewMut::Latency(latency) = query.view_mut()
                {
                    lock(&seen).push(latency.result().1);
                }
                gst::PadProbeReturn::Ok
            },
        );
        assert!(probe_out.send_event(gst::event::Latency::new(before)));
        assert_eq!(
            *lock(&heard),
            [gst::ClockTime::ZERO],
            "the reference hears none"
        );
        // The graph's own queries, on the same thread, are left alone.
        assert_eq!(source_latency(), before);
        graph.set_state(gst::State::Null).unwrap();
    }

    #[test]
    fn a_processor_runs_only_the_switches_that_are_on() {
        gst::init().unwrap();
        let reference = EchoReference::new().unwrap();
        let processing = Processing::new(
            Some(&reference),
            AudioProcessing {
                echo_cancellation: true,
                noise_suppression: false,
            },
        );
        let processor = processing.processor().unwrap().unwrap();
        assert_eq!(processor.property::<String>("probe"), reference.name());
        assert!(processor.property::<bool>("echo-cancel"));
        assert!(!processor.property::<bool>("noise-suppression"));
        assert!(!processor.property::<bool>("gain-control"));
        assert!(!processor.property::<bool>("high-pass-filter"));
        assert!(!processor.property::<bool>("voice-detection"));
    }

    #[test]
    fn nothing_switched_on_or_nothing_to_run_leaves_the_microphone_as_it_is() {
        gst::init().unwrap();
        assert!(processing(false, false).processor().unwrap().is_none());
        let unavailable = Processing::new(None, AudioProcessing::default());
        assert!(unavailable.processor().unwrap().is_none());
    }

    #[test]
    fn only_a_different_setting_is_a_change() {
        gst::init().unwrap();
        let mut processing = processing(true, true);
        assert!(!processing.change(AudioProcessing::default()));
        assert!(processing.change(AudioProcessing::OFF));
        assert!(processing.processor().unwrap().is_none());

        let mut unavailable = Processing::new(None, AudioProcessing::default());
        assert!(
            !unavailable.change(AudioProcessing::OFF),
            "nothing to rebuild"
        );
    }
}
