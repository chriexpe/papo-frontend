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
//! for about 200 ms after unmute. Gain control and the high-pass filter stay off: measured so
//! far, gain control raised quiet speech and the noise between words alike.
//!
//! Every processor also detects speech, for voice activity's automatic sensitivity
//! (`transmission_gate.rs` reads it); detection only listens. While that sensitivity is wanted a
//! capture gets a processor even with both switches off, for its detector alone.

use crate::{
    diagnostics,
    pipeline::{MediaResult, element},
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::AudioProcessing;
use std::sync::atomic::{AtomicU64, Ordering};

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
/// `gst_webrtc_echo_probe_src_event`; the same in 1.24, 1.26 and main; the policy dates from the
/// 2016 synchronisation rewrite). Behind the jitter buffer and decoder the canceller then starts
/// late and settles higher. Measured in a call, three runs: 1–14 dB less echo in the first half
/// second after each start, unmute or speaker switch and 37–43 dB settled, against 32–38 dB and
/// 60 dB with that one query answered with no upstream latency, which is done here. Validating
/// this on physical devices is still pending: it relies on the sink playing when the graph's
/// latency says.
///
/// Remove once webrtcechoprobe no longer offsets the reference by its upstream latency (not
/// reported upstream yet; Bugzilla 768009). The probe must stay with exactly one element after
/// it, which all of the graph's latency queries pass.
///
/// Every other latency query reaches the probe from the element after it, and is marked on its
/// way through that link; the probe's own starts at the probe, so it is the one unmarked latency
/// query its input sees. Nothing is kept between queries: one that fails, is flushed or never
/// comes leaves nothing for the next.
fn align_with_playback(probe: &gst::Element) -> Option<()> {
    probe
        .static_pad("src")?
        .connect_linked(|_, downstream| mark_queries_through(downstream));
    probe.static_pad("sink")?.add_probe(
        gst::PadProbeType::QUERY_UPSTREAM | gst::PadProbeType::PULL,
        |_, info| {
            if let Some(gst::PadProbeData::Query(query)) = &mut info.data
                && !query
                    .structure()
                    .is_some_and(|fields| fields.has_field(FROM_DOWNSTREAM))
                && let gst::QueryViewMut::Latency(latency) = query.view_mut()
            {
                let (live, _upstream, max) = latency.result();
                latency.set(live, gst::ClockTime::ZERO, max);
            }
            gst::PadProbeReturn::Ok
        },
    )?;
    Some(())
}

/// The field an ordinary latency query carries once past the element after the probe.
const FROM_DOWNSTREAM: &str = "papo-from-downstream";

/// Marks each latency query that `downstream`, the element after the probe, sends it. A query
/// passed between pads has one owner, its sender, and is written by whoever answers it; the
/// binding hands probes it mutably on that basis.
fn mark_queries_through(downstream: &gst::Pad) {
    downstream.add_probe(gst::PadProbeType::QUERY_UPSTREAM, |_, info| {
        if let Some(gst::PadProbeData::Query(query)) = &mut info.data
            && matches!(query.view(), gst::QueryView::Latency(_))
        {
            query.structure_mut().set(FROM_DOWNSTREAM, true);
        }
        gst::PadProbeReturn::Ok
    });
}

/// What each microphone capture is built with: the call's reference and the person's switches.
pub(crate) struct Processing {
    /// The call's echo reference; none outside a call, where nothing is echoed.
    reference: Option<String>,
    /// Whether `webrtcdsp` runs here and hasn't failed.
    available: bool,
    settings: AudioProcessing,
    /// Voice activity's automatic sensitivity wants a speech detector.
    detects_speech: bool,
}

impl Processing {
    pub fn new(reference: Option<&EchoReference>, settings: AudioProcessing) -> Self {
        Self {
            available: reference.is_some(),
            reference: reference.map(EchoReference::name),
            settings,
            detects_speech: false,
        }
    }

    /// For a microphone outside a call: noise suppression as `settings` say, never echo
    /// cancellation, which has nothing to cancel there.
    pub fn without_call(settings: AudioProcessing) -> Self {
        Self {
            reference: None,
            available: audio_processing_available(),
            settings,
            detects_speech: false,
        }
    }

    /// Records new switches; `true` if captures are now built differently. Without processing
    /// they never are.
    pub fn change(&mut self, settings: AudioProcessing) -> bool {
        let changed = self.settings != settings && self.available;
        self.settings = settings;
        changed
    }

    /// Records whether a speech detector is wanted; `true` if captures are now built differently:
    /// only with both switches off does a capture's processor come or go with it.
    pub fn detect_speech(&mut self, wanted: bool) -> bool {
        let changed = self.detects_speech != wanted
            && self.available
            && !self.cancels_echo()
            && !self.settings.noise_suppression;
        self.detects_speech = wanted;
        changed
    }

    /// Whether a capture's processor cancels echo.
    pub fn cancels_echo(&self) -> bool {
        self.available && self.reference.is_some() && self.settings.echo_cancellation
    }

    /// Stops processing for the rest of the call, after it failed: the microphone matters more.
    pub fn give_up(&mut self) {
        self.available = false;
    }

    /// The processor for a new capture, or `None` when nothing is switched on, no speech
    /// detector is wanted, or processing can't run: the capture then passes the microphone
    /// through as it is.
    pub fn processor(&self) -> MediaResult<Option<gst::Element>> {
        if !self.available {
            return Ok(None);
        }
        let echo_cancellation = self.cancels_echo();
        let noise_suppression = self.settings.noise_suppression;
        if !echo_cancellation && !noise_suppression && !self.detects_speech {
            return Ok(None);
        }
        let processor = element("webrtcdsp")?;
        if let Some(reference) = self.reference.as_ref().filter(|_| echo_cancellation) {
            processor.set_property("probe", reference);
        }
        processor.set_property("echo-cancel", echo_cancellation);
        processor.set_property("noise-suppression", noise_suppression);
        // The default, chosen by measurement: stronger levels take more noise from the pauses,
        // but what they do to speech is a matter of listening.
        processor.set_property_from_str("noise-suppression-level", "moderate");
        // On by default in `webrtcdsp`; nothing has shown they help yet.
        processor.set_property("gain-control", false);
        processor.set_property("high-pass-filter", false);
        // Only listens; it posts `voice-activity` as speech starts and stops.
        processor.set_property("voice-detection", true);
        Ok(Some(processor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex, PoisonError};

    /// Whether `webrtcdsp` is here to test. It is optional, and Ubuntu 24.04's plugins-bad lacks
    /// it: a test that needs it then says it was not run.
    fn webrtcdsp_here() -> bool {
        gst::init().unwrap();
        let here = audio_processing_available();
        if !here {
            eprintln!("not run: webrtcdsp is not installed");
        }
        here
    }

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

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
        if !webrtcdsp_here() {
            return;
        }
        let first = EchoReference::new().unwrap();
        let second = EchoReference::new().unwrap();
        assert_ne!(first.name(), second.name());
    }

    #[test]
    fn only_the_references_own_query_hears_no_upstream_latency() {
        if !webrtcdsp_here() {
            return;
        }
        let reference = EchoReference::new().unwrap();
        let source = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .build()
            .unwrap();
        // Synchronised, as the call's speaker is: the graph asks only such sinks.
        let sink = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .unwrap();
        let graph = gst::Pipeline::new();
        graph.add_many([&source, &reference.probe, &sink]).unwrap();
        gst::Element::link_many([&source, &reference.probe, &sink]).unwrap();
        graph.set_state(gst::State::Playing).unwrap();
        let _ = graph.state(gst::ClockTime::from_seconds(5));
        let probe_out = reference.probe.static_pad("src").unwrap();
        // As the graph asks: from the element after the reference.
        let after = sink.static_pad("sink").unwrap();
        let source_latency = || {
            let mut query = gst::query::Latency::new();
            assert!(after.peer_query(&mut query));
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
        lock(&heard).clear();
        assert_eq!(source_latency(), before);
        assert_eq!(*lock(&heard), [before]);
        // And as the graph itself asks, through every sink.
        let mut whole = gst::query::Latency::new();
        assert!(graph.query(&mut whole));
        assert!(whole.result().1 >= before);
        assert!(lock(&heard).iter().all(|seen| *seen == before));
        graph.set_state(gst::State::Null).unwrap();
    }

    #[test]
    fn a_processor_runs_only_the_switches_that_are_on() {
        if !webrtcdsp_here() {
            return;
        }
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
        assert!(
            processor.property::<bool>("voice-detection"),
            "it only listens"
        );
    }

    #[test]
    fn nothing_switched_on_or_nothing_to_run_leaves_the_microphone_as_it_is() {
        gst::init().unwrap();
        let unavailable = Processing::new(None, AudioProcessing::default());
        assert!(unavailable.processor().unwrap().is_none());
        if webrtcdsp_here() {
            assert!(processing(false, false).processor().unwrap().is_none());
        }
    }

    #[test]
    fn speech_detection_alone_takes_a_processor_only_with_both_switches_off() {
        if !webrtcdsp_here() {
            return;
        }
        let mut off = processing(false, false);
        assert!(off.detect_speech(true), "captures now get a processor");
        let processor = off.processor().unwrap().unwrap();
        assert!(!processor.property::<bool>("echo-cancel"));
        assert!(!processor.property::<bool>("noise-suppression"));
        assert!(processor.property::<bool>("voice-detection"));
        assert!(off.detect_speech(false));
        assert!(off.processor().unwrap().is_none());

        let mut on = processing(true, true);
        assert!(!on.detect_speech(true), "its processor already detects");
    }

    #[test]
    fn without_a_call_only_noise_is_suppressed() {
        if !webrtcdsp_here() {
            return;
        }
        let both = AudioProcessing {
            echo_cancellation: true,
            noise_suppression: true,
        };
        let processor = Processing::without_call(both).processor().unwrap().unwrap();
        assert!(!processor.property::<bool>("echo-cancel"));
        assert!(processor.property::<bool>("noise-suppression"));
        let echo_only = AudioProcessing {
            echo_cancellation: true,
            noise_suppression: false,
        };
        assert!(
            Processing::without_call(echo_only)
                .processor()
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn only_a_different_setting_is_a_change() {
        gst::init().unwrap();
        let mut unavailable = Processing::new(None, AudioProcessing::default());
        assert!(
            !unavailable.change(AudioProcessing::OFF),
            "nothing to rebuild"
        );
        if webrtcdsp_here() {
            let mut processing = processing(true, true);
            assert!(!processing.change(AudioProcessing::default()));
            assert!(processing.change(AudioProcessing::OFF));
            assert!(processing.processor().unwrap().is_none());
        }
    }
}
