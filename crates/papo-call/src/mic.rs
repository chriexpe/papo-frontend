//! Owns the permanent send-only Opus line and the microphone source opened only while unmuted,
//! on the device the host chose (`device_route.rs` decides which).
//!
//! A capture (`capture.rs`) is the device, conversion to the line's format, and audio processing
//! (echo cancellation, noise suppression; `audio_processing.rs`), which closes with the device
//! and starts fresh when it opens, when the speaker changes and when a switch does. The line:
//! the mixer (capture and a device-free silence), the input volume (the person's gain), a
//! `level` measuring what the microphone gives (the Test microphone's meter), the transmission
//! gate's valve (push to talk, sensitivity; `transmission_gate.rs`), a `level` measuring what is
//! sent (the RFC 6464 level), Opus, RTP. The input volume comes after processing, so a gain
//! above 100 % that clips never reaches the echo canceller, whose model of the echo is linear.

use crate::{
    audio_processing::Processing,
    capture::Capture,
    device_route::DeviceRoute,
    diagnostics,
    negotiation::{opus_caps, sender},
    pipeline::{Branch, MediaResult, RequestedPad, element, filter, live_silence},
    platform::MediaDevices,
    send_chain::SendChain,
    transmission_gate::TransmissionGate,
    transport_cc,
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{AudioDeviceKind, AudioProcessing, CaptureState, MediaReportKind, MediaWarning};

pub(crate) struct Mic {
    input: gst::Element,
    pub rtp: gst::Pad,
    /// Where the line's sound leaves the `level` ahead of the gate, carrying the microphone's
    /// level as it would be sent: the Test microphone's meter while the call's microphone is
    /// open, whether push to talk lets it through or not.
    pub level_out: gst::Pad,
    capture: Option<Capture>,
    /// The person's microphone gain, on the line so it outlives every capture device.
    input_volume: gst::Element,
    /// What each capture's processing is built with.
    processing: Processing,
    /// Processing failed and the microphone went on without it; reported once.
    processing_lost: bool,
    /// Speech detection failed and voice activity fell back to sending everything; reported once.
    speech_detection_lost: bool,
    /// The peer takes the line's sound: the transport connected. Before then the line holds the
    /// capture's sound in place, so its processor can't be swapped.
    line_flowing: bool,
    route: DeviceRoute,
    /// The line's transmission gate, told which processor detects speech.
    gate: TransmissionGate,
    _line: Branch,
    _silence: Branch,
}

pub(crate) fn pcm_caps() -> gst::Caps {
    gst::Caps::builder("audio/x-raw")
        .field("format", "S16LE")
        .field("layout", "interleaved")
        .field("rate", 48_000i32)
        .field("channels", 2i32)
        .build()
}

impl Mic {
    pub fn new(
        graph: &gst::Pipeline,
        peer: &gst::Element,
        input_volume_percent: u16,
        processing: Processing,
        gate: &TransmissionGate,
    ) -> MediaResult<Self> {
        let input = element("audiomixer")?;
        input.set_property("ignore-inactive-pads", true);
        let input_volume = element("volume")?;
        input_volume.set_property("volume", gain(input_volume_percent));
        let sending = SendChain::new(gate)?;
        let level_out = sending.measured.clone();
        let caps = opus_caps();
        let mut advertised = caps.clone();
        if let Some(fields) = advertised.make_mut().structure_mut(0) {
            fields.set(
                "extmap-9",
                gst::Array::new(["", "urn:ietf:params:rtp-hdrext:ssrc-audio-level", "vad=on"]),
            );
        }
        transport_cc::offer(advertised.make_mut());
        let (target, _) = sender(peer, &advertised)?;
        let rtp = target.pad.clone();
        let mut elements = vec![input.clone(), filter(&pcm_caps())?, input_volume.clone()];
        elements.extend(sending.elements);
        elements.push(filter(&caps)?);
        let line = Branch::attach(graph, elements, None, Some(target))?;

        // A device-free source keeps the RTP caps, Opus timestamps and microphone m-line
        // stable while muted. Receivers can hear audio even if capture fails to open.
        let silence = live_silence()?;
        let silence = Branch::attach(
            graph,
            vec![silence, filter(&pcm_caps())?],
            None,
            Some(RequestedPad::new(&input, "sink_%u")?),
        )?;
        Ok(Self {
            input,
            rtp,
            level_out,
            capture: None,
            input_volume,
            processing,
            processing_lost: false,
            speech_detection_lost: false,
            line_flowing: false,
            route: DeviceRoute::new(AudioDeviceKind::Microphone),
            gate: gate.clone(),
            _line: line,
            _silence: silence,
        })
    }

    /// Closes the microphone while `muted`; otherwise keeps it open on the device the host's
    /// choice says, reopening only when that changed. Reports the capture state, a missing
    /// microphone, and any change of fallback; returns whether it opened a capture.
    pub fn update(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
        muted: bool,
        reports: &mut Vec<MediaReportKind>,
    ) -> bool {
        let reopen = !muted && (self.capture.is_none() || self.route.needs_reopen(devices));
        if muted {
            self.release();
        } else if reopen {
            self.reopen(graph, devices);
        }
        self.report(muted, reports);
        reopen
    }

    /// Part of the open microphone, `source`, failed while running. If it was the processor, the
    /// call goes on without processing on the same microphone. If it was the device, the default
    /// takes over from a chosen one; the default failing leaves the call listen-only.
    pub fn failed(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
        source: &gst::Object,
        reports: &mut Vec<MediaReportKind>,
    ) {
        if self
            .capture
            .as_ref()
            .is_some_and(|capture| capture.owns_processor(source))
        {
            self.lose_processing();
            self.reopen(graph, devices);
        } else {
            self.capture = None;
            if self.route.failed() {
                self.reopen(graph, devices);
            }
        }
        self.report(false, reports);
    }

    /// Turns echo cancellation or noise suppression on or off. An open microphone gets a fresh
    /// processor, since processing is set up as it starts; a closed one uses it next time.
    pub async fn set_processing(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
        settings: AudioProcessing,
        reports: &mut Vec<MediaReportKind>,
    ) {
        if self.processing.change(settings) && self.capture.is_some() {
            self.refresh(graph, devices).await;
            self.report(false, reports);
        }
    }

    /// Whether voice activity's automatic sensitivity wants speech detected. Only with both
    /// processing switches off does that change how a capture is built: an open microphone then
    /// gets a processor for its detector, or loses it.
    pub async fn detect_speech(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
        wanted: bool,
        reports: &mut Vec<MediaReportKind>,
    ) {
        if self.processing.detect_speech(wanted) && self.capture.is_some() {
            self.refresh(graph, devices).await;
            self.report(false, reports);
        }
    }

    /// After the host's device notification: follows the microphone choice as [`Mic::update`]
    /// does. If the call's sound moved to another speaker, the echo the processor learnt is no
    /// longer the room's, and a fresh one learns the new one faster (measured): an open
    /// microphone gets one, unless it was just opened.
    pub async fn devices_changed(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
        muted: bool,
        speaker_moved: bool,
        reports: &mut Vec<MediaReportKind>,
    ) {
        let reopened = self.update(graph, devices, muted, reports);
        if speaker_moved && !reopened {
            self.speaker_changed(graph, devices, reports).await;
        }
    }

    /// A fresh processor for an open microphone that cancels echo.
    async fn speaker_changed(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
        reports: &mut Vec<MediaReportKind>,
    ) {
        if self.capture.is_some() && self.processing.cancels_echo() {
            self.refresh(graph, devices).await;
            self.report(false, reports);
        }
    }

    /// Gives the open microphone a fresh processor. While the line flows the device stays open;
    /// before then, or if its sound never holds, the device opens anew, as a mute and unmute
    /// would (a parked line holds the device's sound in place).
    async fn refresh(&mut self, graph: &gst::Pipeline, devices: &dyn MediaDevices) {
        let mut processor_failed = false;
        let renewed = match &mut self.capture {
            Some(capture) if self.line_flowing => capture
                .renew(graph, &self.input, &self.processing, &mut processor_failed)
                .await
                .is_ok(),
            _ => false,
        };
        if processor_failed {
            self.lose_processing();
        }
        if !renewed {
            self.reopen(graph, devices);
        }
    }

    /// The transport connected: the line's sound flows from now on.
    pub fn line_flows(&mut self) {
        self.line_flowing = true;
    }

    /// The call goes on without the processor; the next report says what was actually lost.
    fn lose_processing(&mut self) {
        diagnostics::processing_failed();
        let lost_processing = self.processing.runs_processing();
        let lost_detection = self.processing.wants_speech_detection();
        self.processing.give_up();
        if lost_processing {
            self.processing_lost = true;
        }
        if lost_detection {
            self.speech_detection_lost = true;
        }
    }

    fn reopen(&mut self, graph: &gst::Pipeline, devices: &dyn MediaDevices) {
        // The old device closes before another opens: some can't be open twice. Its processor
        // goes with it and lets go of the echo reference for the next one.
        self.release();
        let input = self.input.clone();
        let processing = &self.processing;
        let mut processor_failed = false;
        self.capture = self.route.open(devices, |source| {
            Capture::open(graph, &input, source, processing, &mut processor_failed)
        });
        if processor_failed {
            self.lose_processing();
        }
    }

    fn report(&mut self, muted: bool, reports: &mut Vec<MediaReportKind>) {
        // Every change of capture ends here: the gate hears only the processor open now.
        self.gate
            .detect_with(
                self.capture
                    .as_ref()
                    .and_then(Capture::processor)
                    .filter(|processor| {
                        // A detector that is off, or a no-op on this build, never says it hears speech.
                        crate::audio_processing::detects_speech(processor)
                    }),
            );
        let state = if muted {
            CaptureState::Inactive
        } else if self.capture.is_some() {
            CaptureState::Active
        } else {
            CaptureState::Unavailable
        };
        // The capture state comes last: it closes every microphone update.
        reports.extend(self.route.fallback_change());
        if std::mem::take(&mut self.processing_lost) {
            reports.push(MediaReportKind::Warning(
                MediaWarning::AudioProcessingUnavailable,
            ));
        }
        if std::mem::take(&mut self.speech_detection_lost) {
            reports.push(MediaReportKind::Warning(
                MediaWarning::SpeechDetectionUnavailable,
            ));
        }
        if state == CaptureState::Unavailable {
            reports.push(MediaReportKind::Warning(
                MediaWarning::MicrophoneUnavailable,
            ));
        }
        reports.push(MediaReportKind::MicCapture(state));
    }

    pub fn set_input_volume(&self, percent: u16) {
        self.input_volume.set_property("volume", gain(percent));
    }

    pub fn is_open(&self) -> bool {
        self.capture.is_some()
    }

    pub fn owns_capture(&self, source: &gst::Object) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|capture| capture.owns(source))
    }

    pub fn release(&mut self) {
        self.capture = None;
        self.gate.detect_with(None);
        self.route.closed();
    }
}

/// A volume in percent as the `volume` element's linear factor (`100` → `1.0`).
pub(crate) fn gain(percent: u16) -> f64 {
    f64::from(percent) / 100.0
}
