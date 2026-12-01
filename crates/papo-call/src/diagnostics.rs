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

pub(crate) fn camera_format(format: &str) {
    log::info!("Call camera captured as {format}");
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
    log::warn!(
        "Media graph error: factory={factory:?}, domain={:?}, stream={:?}, resource={:?}, flow={flow:?}",
        error.domain(),
        error.kind::<gst::StreamError>(),
        error.kind::<gst::ResourceError>()
    );
}
