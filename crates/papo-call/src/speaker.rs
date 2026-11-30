//! The call's output device: the sink at the end of the mixed call audio, on the device the host
//! chose, swapped mid-call without stopping the mix. What feeds it belongs to `receive_audio.rs`.
//!
//! `pulsesink` buffers 200 ms by default, all of it added to the call's latency, so it is asked
//! for less (`OUTPUT_BUFFER_US`), also when `autoaudiosink` creates it. Other platforms' sinks
//! keep their own until measured there.
//!
//! A swap holds the feed with a blocking probe, so no buffer reaches a sink while it is unlinked
//! (an unlinked push would stop the feeding queue for good). PipeWire links a `pulsesink` whose
//! device is gone to the default output itself, without an error; the catalog listing is what
//! tells the engine to stand the default in (measured).

use crate::{
    MediaDevices,
    device_route::DeviceRoute,
    diagnostics,
    pipeline::{Branch, MediaResult, PadProbe},
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{AudioDeviceKind, MediaFatalError, MediaReportKind};

/// The audio sink's ring buffer: what it holds ahead of the device, and so adds to the call's
/// latency. Its writes, `OUTPUT_WRITE_US`, are the smallest step it fills by.
const OUTPUT_BUFFER_US: i64 = 40_000;
const OUTPUT_WRITE_US: i64 = 10_000;

/// What a speaker update did.
pub(crate) struct SpeakerUpdate {
    /// The call's sound now plays on another device.
    pub moved: bool,
    /// The change of fallback, if any.
    pub fallback: Option<MediaReportKind>,
}

pub(crate) struct Speaker {
    feed: gst::Pad,
    sink: Option<Branch>,
    route: DeviceRoute,
    /// Holds the feed once the output is silenced, until the graph stops.
    held: Option<PadProbe>,
}

impl Speaker {
    /// Attaches the chosen output (or the default) to `feed`. A call without any output can't
    /// start.
    pub fn new(
        graph: &gst::Pipeline,
        feed: gst::Pad,
        devices: &dyn MediaDevices,
    ) -> MediaResult<Self> {
        let mut route = DeviceRoute::new(AudioDeviceKind::Speaker);
        let sink = route.open(devices, |sink| attach(graph, &feed, sink));
        if sink.is_none() {
            return Err(MediaFatalError::DeviceError);
        }
        Ok(Self {
            feed,
            sink,
            route,
            held: None,
        })
    }

    /// After the host's device notification: moves to the device its choice says, if that is
    /// not the open one, and says whether it moved and how the fallback changed. When the feed
    /// never holds (the old sink stopped taking data), the old sink stays and the next
    /// notification tries again.
    ///
    /// # Errors
    /// `DeviceError` when the old sink is gone and no output could be opened.
    pub async fn update(
        &mut self,
        graph: &gst::Pipeline,
        devices: &dyn MediaDevices,
    ) -> MediaResult<SpeakerUpdate> {
        if !self.route.needs_reopen(devices) {
            return Ok(SpeakerUpdate {
                moved: false,
                fallback: self.route.fallback_change(),
            });
        }
        let Ok(held) = PadProbe::blocked(&self.feed).await else {
            diagnostics::speaker_held_back();
            return Ok(SpeakerUpdate {
                moved: false,
                fallback: None,
            });
        };
        self.sink = None;
        self.route.closed();
        let feed = self.feed.clone();
        self.sink = self.route.open(devices, |sink| attach(graph, &feed, sink));
        drop(held);
        if self.sink.is_none() {
            return Err(MediaFatalError::DeviceError);
        }
        Ok(SpeakerUpdate {
            moved: true,
            fallback: self.route.fallback_change(),
        })
    }

    /// The report for a fallback made while opening the first output.
    pub fn fallback_change(&mut self) -> Option<MediaReportKind> {
        self.route.fallback_change()
    }

    /// Stops the output for good, leaving the feed held so nothing reaches the closed sink:
    /// what the call still holds is never heard.
    pub fn silence(&mut self) {
        self.held.get_or_insert_with(|| PadProbe::block(&self.feed));
        self.drain();
    }

    pub fn drain(&mut self) {
        self.sink = None;
        self.route.closed();
    }
}

fn attach(graph: &gst::Pipeline, feed: &gst::Pad, sink: gst::Element) -> MediaResult<Branch> {
    keep_buffer_short(&sink);
    Branch::attach(graph, vec![sink], Some(feed), None)
}

/// Asks `sink`, or the `pulsesink` it creates inside itself, for the call's short buffer.
fn keep_buffer_short(sink: &gst::Element) {
    fn ask(sink: &gst::Element) {
        let measured = sink
            .factory()
            .is_some_and(|factory| factory.name() == "pulsesink");
        if measured && sink.has_property("buffer-time") && sink.has_property("latency-time") {
            sink.set_property("buffer-time", OUTPUT_BUFFER_US);
            sink.set_property("latency-time", OUTPUT_WRITE_US);
        }
    }
    ask(sink);
    if let Some(wrapper) = sink.downcast_ref::<gst::Bin>() {
        wrapper.connect_deep_element_added(|_, _, inner| ask(inner));
    }
}
