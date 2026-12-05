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
use papo_sdk::{AudioProcessing, NoiseSuppressionLevel};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// Whether this GStreamer can run echo cancellation and noise suppression; a client leaves the
/// switches out when it can't. Call after [`crate::init_gstreamer`].
#[must_use]
pub fn audio_processing_available() -> bool {
    ["webrtcdsp", "webrtcechoprobe"]
        .iter()
        .all(|name| gst::ElementFactory::find(name).is_some())
}

/// Whether this `webrtcdsp` has a working speech detector. One built against
/// webrtc-audio-processing 2 (GStreamer prefers it when both are installed) keeps the
/// `voice-detection` switch but turns it into a no-op that reads back off, and would never say
/// it hears speech. Call after [`crate::init_gstreamer`].
#[must_use]
pub fn speech_detection_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let Ok(processor) = gst::ElementFactory::make("webrtcdsp").build() else {
            return false;
        };
        processor.set_property("voice-detection", true);
        detects_speech(&processor)
    })
}

/// Whether `processor`'s speech detector is on and works.
pub(crate) fn detects_speech(processor: &gst::Element) -> bool {
    processor.find_property("voice-detection").is_some()
        && processor.property::<bool>("voice-detection")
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
            && speech_detection_available()
            && !self.cancels_echo()
            && !self.settings.noise_suppression;
        self.detects_speech = wanted;
        changed
    }

    /// Whether a capture's processor cancels echo.
    pub fn cancels_echo(&self) -> bool {
        self.available && self.reference.is_some() && self.settings.echo_cancellation
    }

    /// Whether a capture's processor runs echo cancellation or noise suppression.
    pub fn runs_processing(&self) -> bool {
        self.available && (self.cancels_echo() || self.settings.noise_suppression)
    }

    /// Whether a capture's processor is wanted for automatic speech detection.
    pub fn wants_speech_detection(&self) -> bool {
        self.available && self.detects_speech && speech_detection_available()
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
        let detects_speech = self.detects_speech && speech_detection_available();
        if !echo_cancellation && !noise_suppression && !detects_speech {
            return Ok(None);
        }
        let processor = element("webrtcdsp")?;
        if let Some(reference) = self.reference.as_ref().filter(|_| echo_cancellation) {
            processor.set_property("probe", reference);
        }
        processor.set_property("echo-cancel", echo_cancellation);
        processor.set_property("noise-suppression", noise_suppression);
        let level = match self.settings.noise_suppression_level {
            NoiseSuppressionLevel::Low => "low",
            NoiseSuppressionLevel::Moderate => "moderate",
            NoiseSuppressionLevel::High => "high",
            NoiseSuppressionLevel::VeryHigh => "very-high",
        };
        processor.set_property_from_str("noise-suppression-level", level);
        // On by default in `webrtcdsp`; nothing has shown they help yet.
        processor.set_property("gain-control", false);
        processor.set_property("high-pass-filter", false);
        // Only listens; it posts `voice-activity` as speech starts and stops.
        processor.set_property("voice-detection", true);
        Ok(Some(processor))
    }
}

#[cfg(test)]
#[path = "audio_processing_tests.rs"]
mod tests;
