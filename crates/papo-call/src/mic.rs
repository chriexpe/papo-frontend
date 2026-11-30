//! Owns the permanent send-only Opus line and the microphone source opened only while unmuted,
//! on the device the host chose (`device_route.rs` decides which).

use crate::{
    device_route::DeviceRoute,
    negotiation::{opus_caps, sender},
    pipeline::{Branch, MediaResult, RequestedPad, element, filter, queue},
    platform::MediaDevices,
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_rtp as rtp;
use papo_sdk::{AudioDeviceKind, CaptureState, MediaFatalError, MediaReportKind, MediaWarning};
use rtp::prelude::*;

const CAPTURE_QUEUE_NS: u64 = 80_000_000;

pub(crate) struct Mic {
    input: gst::Element,
    pub rtp: gst::Pad,
    capture: Option<Branch>,
    route: DeviceRoute,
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
    pub fn new(graph: &gst::Pipeline, peer: &gst::Element) -> MediaResult<Self> {
        let input = element("audiomixer")?;
        input.set_property("ignore-inactive-pads", true);
        let level = element("level")?;
        level.set_property("audio-level-meta", true);
        level.set_property("post-messages", false);
        level.set_property("interval", 20_000_000u64);
        let encoder = element("opusenc")?;
        encoder.set_property("bitrate", 48_000i32);
        encoder.set_property("inband-fec", true);
        encoder.set_property("packet-loss-percentage", 10i32);
        encoder.set_property_from_str("audio-type", "voice");
        let pay = element("rtpopuspay")?;
        pay.set_property("pt", 111u32);
        let extension =
            rtp::RTPHeaderExtension::create_from_uri("urn:ietf:params:rtp-hdrext:ssrc-audio-level")
                .ok_or(MediaFatalError::DeviceError)?;
        extension.set_id(9);
        pay.emit_by_name::<()>("add-extension", &[&extension]);
        let caps = opus_caps();
        let mut advertised = caps.clone();
        if let Some(fields) = advertised.make_mut().structure_mut(0) {
            fields.set(
                "extmap-9",
                gst::Array::new(["", "urn:ietf:params:rtp-hdrext:ssrc-audio-level", "vad=on"]),
            );
        }
        let (target, _) = sender(peer, &advertised)?;
        let rtp = target.pad.clone();
        let line = Branch::attach(
            graph,
            vec![
                input.clone(),
                filter(&pcm_caps())?,
                level,
                encoder,
                pay,
                filter(&caps)?,
            ],
            None,
            Some(target),
        )?;

        // A device-free source keeps the RTP caps, Opus timestamps and microphone m-line
        // stable while muted. Receivers can hear audio even if capture fails to open.
        let silence = element("audiotestsrc")?;
        silence.set_property("is-live", true);
        silence.set_property_from_str("wave", "silence");
        let silence = Branch::attach(
            graph,
            vec![silence, filter(&pcm_caps())?],
            None,
            Some(RequestedPad::new(&input, "sink_%u")?),
        )?;
        Ok(Self {
            input,
            rtp,
            capture: None,
            route: DeviceRoute::new(AudioDeviceKind::Microphone),
            _line: line,
            _silence: silence,
        })
    }

    /// Closes the microphone while `muted`; otherwise keeps it open on the device the host's
    /// choice says, reopening only when that changed. Reports the capture state, a missing
    /// microphone, and any change of fallback.
    pub fn update(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
        muted: bool,
        reports: &mut Vec<MediaReportKind>,
    ) {
        if muted {
            self.release();
        } else if self.capture.is_none() || self.route.needs_reopen(devices) {
            self.reopen(graph, devices);
        }
        self.report(muted, reports);
    }

    /// The open microphone failed while running. The default takes over from a chosen device;
    /// the default failing leaves the call listen-only.
    pub fn failed(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
        reports: &mut Vec<MediaReportKind>,
    ) {
        self.capture = None;
        if self.route.failed() {
            self.reopen(graph, devices);
        }
        self.report(false, reports);
    }

    fn reopen(&mut self, graph: &gst::Pipeline, devices: &dyn MediaDevices) {
        // The old device closes before another opens: some can't be open twice.
        self.release();
        let input = self.input.clone();
        self.capture = self
            .route
            .open(devices, |source| attach_capture(graph, &input, source));
    }

    fn report(&mut self, muted: bool, reports: &mut Vec<MediaReportKind>) {
        let state = if muted {
            CaptureState::Inactive
        } else if self.capture.is_some() {
            CaptureState::Active
        } else {
            CaptureState::Unavailable
        };
        // The capture state comes last: it closes every microphone update.
        reports.extend(self.route.fallback_change());
        if state == CaptureState::Unavailable {
            reports.push(MediaReportKind::Warning(
                MediaWarning::MicrophoneUnavailable,
            ));
        }
        reports.push(MediaReportKind::MicCapture(state));
    }

    pub fn is_open(&self) -> bool {
        self.capture.is_some()
    }

    pub fn owns_capture(&self, source: &gst::Object) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|branch| branch.owns(source))
    }

    pub fn release(&mut self) {
        self.capture = None;
        self.route.closed();
    }
}

fn attach_capture(
    graph: &gst::Pipeline,
    input: &gst::Element,
    source: gst::Element,
) -> MediaResult<Branch> {
    if source.has_property("preset") {
        source.set_property_from_str("preset", "voice-communication");
    }
    if source.has_property("do-timestamp") {
        source.set_property("do-timestamp", true);
    }
    Branch::attach(
        graph,
        vec![
            source,
            queue(0, CAPTURE_QUEUE_NS)?,
            element("audioconvert")?,
            element("audioresample")?,
            filter(&pcm_caps())?,
        ],
        None,
        Some(RequestedPad::new(input, "sink_%u")?),
    )
}
