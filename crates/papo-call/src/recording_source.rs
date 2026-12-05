//! The element a voice recording reads its microphone through.
//!
//! PipeWire's GStreamer source (`pipewiresrc`) up to 1.6.12 stamps live buffers with the
//! monotonic clock and syncs on those stamps, so a device that changes its latency as it wakes
//! (a USB microphone after idling) can leave the source sleeping between buffers for the rest of
//! a recording: about half the sound never arrives, with no error from PipeWire. Upstream fixed it
//! after 1.6.12 (`ba6ba7d670` "gst: a live source needs to use running_time timestamps",
//! `8837678ba9` "gst: don't sync to clock by default in pipewiresrc"). A recording must keep every
//! sound, so it reads the same microphone through `pulsesrc` (PipeWire's Pulse layer) whenever
//! one can reach a sound server: a chosen microphone by its node name, System default as the
//! server's default. Without `pulsesrc`, or without a server for it, the route's `pipewiresrc`
//! stays. Calls and Test microphone keep the route's element: this is for recordings only.

use gst::prelude::*;
use gstreamer as gst;

/// `source`, the microphone the route opened, as a recording reads it.
pub(crate) fn for_recording(source: gst::Element) -> gst::Element {
    choose(source, pulse_source)
}

/// `source`, or the same microphone through what `make_pulse` makes for its device (`None`
/// for the default), when `source` is `pipewiresrc` and `make_pulse` makes one.
fn choose(
    source: gst::Element,
    make_pulse: impl FnOnce(Option<&str>) -> Option<gst::Element>,
) -> gst::Element {
    let pipewire = source
        .factory()
        .is_some_and(|factory| factory.name() == "pipewiresrc");
    if !pipewire {
        return source;
    }
    // A chosen microphone carries its node's name; the default carries none.
    let node = source
        .has_property("target-object")
        .then(|| source.property::<Option<String>>("target-object"))
        .flatten()
        .filter(|node| !node.is_empty());
    make_pulse(node.as_deref()).unwrap_or(source)
}

/// `pulsesrc` on `device` (the server's default when `None`), if it exists and reaches a sound
/// server: opening it (`Ready`) connects without capturing anything.
fn pulse_source(device: Option<&str>) -> Option<gst::Element> {
    let source = crate::pipeline::element("pulsesrc").ok()?;
    if let Some(device) = device {
        if !source.has_property("device") {
            return None;
        }
        source.set_property("device", device);
    }
    let reached = source.set_state(gst::State::Ready).is_ok();
    let _ = source.set_state(gst::State::Null);
    reached.then_some(source)
}

#[cfg(test)]
mod tests;
