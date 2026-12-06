//! Media diagnostics use typed stages and factory names. GStreamer error strings and structures
//! can contain configuration or wire payloads and never cross this boundary.

use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{MediaFatalError, MediaStartError};

pub(crate) fn initialize() -> Result<(), MediaStartError> {
    crate::init_gstreamer().map_err(|_| MediaStartError::DeviceUnavailable)?;
    for plugin in [
        "webrtcbin",
        "nicesrc",
        "audiomixer",
        "opusenc",
        "opusdec",
        "rtpopuspay",
        "rtpopusdepay",
        "level",
        "rtphdrextclientaudiolevel",
    ] {
        if gst::ElementFactory::find(plugin).is_none() {
            log::warn!("Required media element unavailable: {plugin}");
            return Err(MediaStartError::DeviceUnavailable);
        }
    }
    Ok(())
}

pub(crate) fn codec_selected(element: &gst::Element, direction: &str) {
    if let Some(factory) = element.factory() {
        log::info!("Call video {direction}: {}", factory.name());
    }
}

pub(crate) fn encoder_recovered(what: &str) {
    log::warn!("Call {what} encoder failed at runtime; recovered in-line with software encoder");
}

pub(crate) fn encoder_excluded(factory: &str, node: Option<&str>, kernel_driver: Option<&str>) {
    log::info!(
        "Call video encoder {factory} not used on {} (kernel driver {}): excluded for now \
         (encoder_compatibility.rs)",
        node.unwrap_or("an unnamed device"),
        kernel_driver.unwrap_or("unknown")
    );
}

/// What the send-rate owner asks of a publication (`what`: "camera", "screen"), beside what its
/// encoder put out.
pub(crate) fn video_target(
    what: &str,
    target: crate::send_rate::VideoTarget,
    encoded_bps: Option<u32>,
) {
    use crate::send_rate::VideoTarget;
    let encoded = encoded_bps.map_or_else(
        || "unmeasured".to_owned(),
        |bps| format!("{} kb/s", bps / 1000),
    );
    match target {
        VideoTarget::Send {
            size,
            frames_per_second,
            bitrate_bps,
        } => {
            let size = size.map_or_else(
                || "its own size".to_owned(),
                |size| format!("{}x{}", size.width_px, size.height_px),
            );
            let rate = frames_per_second.map_or_else(String::new, |most| format!(", {most} fps"));
            log::info!(
                "Call {what} sends {size}{rate} at {} kb/s (encoder put out {encoded})",
                bitrate_bps / 1000
            );
        }
        VideoTarget::Suspended => {
            log::info!("Call {what} suspended for bandwidth (encoder put out {encoded})");
        }
    }
}

pub(crate) fn bandwidth_estimated(peer: &gst::Element, bps: u32) {
    log::info!(
        "Call uplink estimate ({}): {} kb/s",
        peer.name(),
        bps / 1000
    );
}

pub(crate) fn camera_format(format: &str) {
    log::info!("Call camera captured as {format}");
}

pub(crate) fn camera_announced(announced: bool) {
    log::info!(
        "Call camera: the server announces it {}",
        if announced { "on" } else { "off" }
    );
}

pub(crate) fn camera_unannounced() {
    log::warn!(
        "Call camera: the server never announced its publication within {} s; turning it off",
        crate::publication::CONFIRM_TIMEOUT.as_secs()
    );
}

pub(crate) fn screen_announced(announced: bool) {
    log::info!(
        "Call screen share: the server announces it {}",
        if announced { "on" } else { "off" }
    );
}

pub(crate) fn screen_unannounced() {
    log::warn!(
        "Call screen share: the server never announced it within {} s; stopping it",
        crate::publication::CONFIRM_TIMEOUT.as_secs()
    );
}

pub(crate) fn screen_source_ended() {
    log::info!("Call screen share: its source ended; stopping it");
}

pub(crate) fn screen_share_ended(end: papo_sdk::ScreenShareEnd, request: u64) {
    log::info!("Call screen share {request} ended: {end:?}");
}

pub(crate) fn preview_destination_unsupported() {
    log::warn!("Call camera preview not shown: its destination isn't one this engine fills");
}

pub(crate) fn video_destination_mismatch() {
    log::warn!("Call video destination rejected: target does not match the route");
}

pub(crate) fn jitter_budget_unset() {
    log::warn!("Received audio keeps the video jitter budget: its jitter buffer was not found");
}

pub(crate) fn latency(latency: gst::ClockTime) {
    log::info!("Call latency now {} ms", latency.mseconds());
}

pub(crate) fn latency_unchanged() {
    log::warn!("Call latency could not be recalculated; the previous one stays");
}

pub(crate) fn processing_unavailable() {
    log::info!("Echo cancellation and noise suppression unavailable: webrtcdsp is not installed");
}

pub(crate) fn processing_failed() {
    log::warn!("Echo cancellation and noise suppression failed; the call goes on without them");
}

pub(crate) fn playback_input_refused() {
    log::warn!("A player's sound couldn't join the call; it goes back to its own device");
}

pub(crate) fn speaker_held_back() {
    log::warn!("Call output not moved: its feed never paused; the current output stays");
}

pub(crate) fn fatal(error: MediaFatalError) {
    log::warn!("Call media stopped: {error:?}");
}

pub(crate) fn graph_error(message: &gst::message::Error) {
    let factory = message
        .src()
        .and_then(|source| source.downcast_ref::<gst::Element>())
        .and_then(gst::Element::factory)
        .map(|factory| factory.name());
    let error = message.error();
    let flow = message.debug().and_then(|debug| {
        ["not-negotiated", "not-linked", "flushing"]
            .into_iter()
            .find(|kind| debug.contains(kind))
    });
    let core = error.kind::<gst::CoreError>();
    log::warn!(
        "Media graph error: factory={factory:?}, domain={:?}, core={core:?}, stream={:?}, resource={:?}, flow={flow:?}",
        error.domain(),
        error.kind::<gst::StreamError>(),
        error.kind::<gst::ResourceError>()
    );
    // A core error (negotiation) says which caps didn't meet: formats and sizes, never a
    // device's or a window's name, which a resource error's debug text can carry.
    if core.is_some() {
        log::warn!("Media graph error, debug: {:?}", message.debug());
    }
}
