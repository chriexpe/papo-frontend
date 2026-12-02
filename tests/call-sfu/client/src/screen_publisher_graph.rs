//! The screen-audio test publisher's GStreamer graph (`screen_publisher.rs`): a `webrtcbin` with
//! its microphone, screen and screen-sound send lines, each a test source, then the receive
//! lines the backend expects in a first offer, whatever arrives on them thrown away.

use super::Result;
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_webrtc as rtc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::mpsc;

/// The receive lines a first offer carries (the backend's default slot counts).
const RECEIVE_VIDEO_LINES: usize = 6;
const RECEIVE_AUDIO_LINES: usize = 8 + 2;

pub(super) type Built = (
    gst::Pipeline,
    gst::Element,
    [rtc::WebRTCRTPTransceiver; 2],
    Arc<AtomicBool>,
    mpsc::UnboundedReceiver<(u32, String)>,
);

/// The publisher's graph, playing: its three send lines first (microphone, screen, screen
/// sound), then the receive lines, whatever arrives on them thrown away. The returned flag gates
/// screen-sound RTP (closed at start so `screen` and `screen_audio` don't race the backend's
/// `voice_state_update` broadcast).
pub(super) fn build(mic_hz: f64, screen_hz: f64) -> Result<Built> {
    let pipeline = gst::Pipeline::new();
    let webrtc = gst::ElementFactory::make("webrtcbin")
        .property_from_str("bundle-policy", "max-bundle")
        .build()?;
    pipeline.add(&webrtc)?;
    send(
        &pipeline,
        &webrtc,
        &tone(mic_hz)?,
        &opus()?,
        &opus_caps(),
        None,
    )?;
    let picture = gst::ElementFactory::make("videotestsrc")
        .property("is-live", true)
        .property_from_str("pattern", "ball")
        .build()?;
    let screen = send(&pipeline, &webrtc, &[picture], &vp8()?, &vp8_caps(), None)?;
    let screen_audio_open = Arc::new(AtomicBool::new(false));
    let screen_sound = send(
        &pipeline,
        &webrtc,
        &tone(screen_hz)?,
        &opus()?,
        &opus_caps(),
        Some(Arc::clone(&screen_audio_open)),
    )?;
    for (count, caps) in [
        (RECEIVE_VIDEO_LINES, vp8_caps()),
        (RECEIVE_AUDIO_LINES, opus_caps()),
    ] {
        for _ in 0..count {
            webrtc.emit_by_name::<Option<rtc::WebRTCRTPTransceiver>>(
                "add-transceiver",
                &[&rtc::WebRTCRTPTransceiverDirection::Recvonly, &caps],
            );
        }
    }
    let graph = pipeline.downgrade();
    webrtc.connect_pad_added(move |_, pad| {
        let Some(graph) = graph.upgrade() else {
            return;
        };
        let Ok(sink) = gst::ElementFactory::make("fakesink")
            .property("async", false)
            .build()
        else {
            return;
        };
        if graph.add(&sink).is_ok() {
            let _ = sink.sync_state_with_parent();
            if let Some(input) = sink.static_pad("sink") {
                let _ = pad.link(&input);
            }
        }
    });
    let (sender, candidates) = mpsc::unbounded_channel();
    webrtc.connect("on-ice-candidate", false, move |values| {
        let index = values.get(1).and_then(|value| value.get::<u32>().ok());
        let candidate = values.get(2).and_then(|value| value.get::<String>().ok());
        // An empty candidate marks the end of gathering, and the backend rejects loopback
        // candidates (validateCandidate).
        if let (Some(index), Some(candidate)) = (index, candidate)
            && !candidate.trim().is_empty()
            && !loopback(&candidate)
        {
            let _ = sender.send((index, candidate));
        }
        None
    });
    pipeline.set_state(gst::State::Playing)?;
    Ok((
        pipeline,
        webrtc,
        [screen, screen_sound],
        screen_audio_open,
        candidates,
    ))
}

/// Links `source` through `encoder` into a new `sendonly` line on `webrtc` that offers `caps`
/// (without them, a line whose encoder has yet to start is left out of the first offer).
/// When `gate` is set, RTP buffers are dropped while it is `false` while sticky `CAPS` events
/// still reach `webrtcbin` so the offer carries `a=ssrc`.
fn send(
    pipeline: &gst::Pipeline,
    webrtc: &gst::Element,
    source: &[gst::Element],
    encoder: &[gst::Element],
    caps: &gst::Caps,
    gate: Option<Arc<AtomicBool>>,
) -> Result<rtc::WebRTCRTPTransceiver> {
    let chain: Vec<gst::Element> = source.iter().chain(encoder).cloned().collect();
    pipeline.add_many(&chain)?;
    gst::Element::link_many(&chain)?;
    let last = chain.last().ok_or("empty chain")?;
    let input = webrtc
        .request_pad_simple("sink_%u")
        .ok_or("no webrtcbin input")?;
    if let Some(open) = gate {
        input.add_probe(
            gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
            move |_, _| {
                if open.load(Ordering::Acquire) {
                    gst::PadProbeReturn::Ok
                } else {
                    gst::PadProbeReturn::Drop
                }
            },
        );
    }
    last.static_pad("src")
        .ok_or("no source pad")?
        .link(&input)?;
    let line = input.property::<rtc::WebRTCRTPTransceiver>("transceiver");
    line.set_property("direction", rtc::WebRTCRTPTransceiverDirection::Sendonly);
    line.set_property("codec-preferences", caps);
    Ok(line)
}

fn loopback(candidate: &str) -> bool {
    candidate
        .split_ascii_whitespace()
        .nth(4)
        .and_then(|address| address.parse::<std::net::IpAddr>().ok())
        .is_some_and(|address| address.is_loopback())
}

fn tone(frequency_hz: f64) -> Result<Vec<gst::Element>> {
    Ok(vec![
        gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property("freq", frequency_hz)
            // Four of these at once stay below full scale.
            .property("volume", 0.15f64)
            .build()?,
        gst::ElementFactory::make("audioconvert").build()?,
        gst::ElementFactory::make("audioresample").build()?,
    ])
}

fn opus() -> Result<Vec<gst::Element>> {
    Ok(vec![
        gst::ElementFactory::make("opusenc").build()?,
        gst::ElementFactory::make("rtpopuspay")
            .property("pt", 111u32)
            .build()?,
    ])
}

fn vp8() -> Result<Vec<gst::Element>> {
    Ok(vec![
        gst::ElementFactory::make("capsfilter")
            .property(
                "caps",
                gst::Caps::builder("video/x-raw")
                    .field("width", 320i32)
                    .field("height", 240i32)
                    .field("framerate", gst::Fraction::new(15, 1))
                    .build(),
            )
            .build()?,
        gst::ElementFactory::make("videoconvert").build()?,
        gst::ElementFactory::make("vp8enc")
            .property("deadline", 1i64)
            .build()?,
        gst::ElementFactory::make("rtpvp8pay")
            .property("pt", 96u32)
            .build()?,
    ])
}

fn opus_caps() -> gst::Caps {
    gst::Caps::builder("application/x-rtp")
        .field("media", "audio")
        .field("encoding-name", "OPUS")
        .field("clock-rate", 48_000i32)
        .field("payload", 111i32)
        .field("encoding-params", "2")
        .build()
}

fn vp8_caps() -> gst::Caps {
    gst::Caps::builder("application/x-rtp")
        .field("media", "video")
        .field("encoding-name", "VP8")
        .field("clock-rate", 90_000i32)
        .field("payload", 96i32)
        .build()
}
