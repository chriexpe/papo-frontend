//! One open shared screen: its source, at most [`MOST_FRAMES_PER_SECOND`], converted once into the
//! call's raw video and fitted within [`LARGEST_PX`] (never scaled up), handed frame by frame to
//! the send line while attached. A screen's size changes with the window shared, so each frame
//! goes with its caps and the line takes the new size from it. Its frame rate is the source's,
//! capped here and by the line, never raised.
//!
//! The capture tells its owner when the source ends (`Event::ScreenEnded`) and whether it ever
//! gave a frame, so a source taken away (a closed window, the system's own stop) is told apart
//! from one that never worked. What should be open, and when, is `screen.rs`'s.

use crate::{
    diagnostics,
    graph_events::{Event, EventQueue},
    pipeline::{MediaResult, element, filter, pad, queue},
    publication::Feed,
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

/// The largest a screen is sent at, in pixels: larger ones are scaled down to fit, keeping their
/// shape and so their text legible; a smaller one is sent at its own size.
const LARGEST_PX: (i32, i32) = (1920, 1080);
/// The most frames a second converted: no publication sends more, and a fast screen's extra
/// frames are dropped before they cost a conversion.
const MOST_FRAMES_PER_SECOND: i32 = 30;

pub(crate) struct ScreenCapture {
    /// The line's input while attached; the sink pushes to it under the lock, so detaching
    /// waits for a push under way.
    input: Arc<Mutex<Option<app::AppSrc>>>,
    /// The source has given a frame.
    flowed: Arc<AtomicBool>,
    /// Isolated capture pipeline so `NULL -> READY -> PAUSED -> PLAYING` runs completely off the
    /// call engine loop and dropping `ScreenCapture` always returns the source to `Null`.
    pipeline: gst::Pipeline,
}

impl ScreenCapture {
    /// Starts capturing `source` in `format` inside an isolated pipeline (`NULL -> READY -> PAUSED
    /// -> PLAYING`). Runs completely off the call engine loop. Bus error and EOS monitoring are
    /// installed before `Playing` and tagged with `serial` (gated by `cancelled`).
    pub fn open(
        source: gst::Element,
        format: &str,
        events: EventQueue,
        serial: u64,
        cancelled: Arc<AtomicBool>,
    ) -> MediaResult<Self> {
        let fitted = gst::Caps::builder("video/x-raw")
            .field("format", format)
            .field("width", gst::IntRange::with_step(2, LARGEST_PX.0, 2))
            .field("height", gst::IntRange::with_step(2, LARGEST_PX.1, 2))
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
            .build();
        let input = Arc::new(Mutex::new(None::<app::AppSrc>));
        let flowed = Arc::new(AtomicBool::new(false));
        let sink = sink(
            Arc::clone(&input),
            Arc::clone(&flowed),
            events.clone(),
            serial,
            Arc::clone(&cancelled),
        );
        let buffered = queue(2, 0)?;
        square_pixels(&pad(&buffered, "src")?);
        let limit = element("videorate")?;
        limit.set_property("drop-only", true);
        limit.set_property("max-rate", MOST_FRAMES_PER_SECOND);
        let pipeline = gst::Pipeline::new();
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));
        let elements = vec![
            source.clone(),
            buffered,
            limit,
            element("videoconvert")?,
            element("videoscale")?,
            filter(&fitted)?,
            sink.upcast(),
        ];
        for el in &elements {
            if pipeline.add(el).is_err() {
                let _ = pipeline.set_state(gst::State::Null);
                let _ = source.set_state(gst::State::Null);
                return Err(papo_sdk::MediaFatalError::DeviceError);
            }
        }
        if gst::Element::link_many(&elements).is_err() {
            let _ = pipeline.set_state(gst::State::Null);
            return Err(papo_sdk::MediaFatalError::DeviceError);
        }
        // Install error monitoring before `Playing` so early startup or streaming-thread errors
        // are preserved by `serial` until the engine installs or rejects the capture.
        if let Some(bus) = pipeline.bus() {
            let err_flowed = Arc::clone(&flowed);
            let reported = AtomicBool::new(false);
            bus.set_sync_handler(move |_, message| {
                if let gst::MessageView::Error(error) = message.view() {
                    diagnostics::graph_error(error);
                    if !cancelled.load(Ordering::Acquire) && !reported.swap(true, Ordering::AcqRel)
                    {
                        events.push(Event::ScreenCaptureFailed {
                            serial,
                            flowed: err_flowed.load(Ordering::Acquire),
                        });
                    }
                }
                gst::BusSyncReply::Drop
            });
        }
        if pipeline.set_state(gst::State::Playing).is_err() {
            if let Some(bus) = pipeline.bus() {
                bus.unset_sync_handler();
            }
            let _ = pipeline.set_state(gst::State::Null);
            return Err(papo_sdk::MediaFatalError::DeviceError);
        }
        let capture = Self {
            input,
            flowed,
            pipeline,
        };
        #[cfg(test)]
        assert_ne!(
            source.name().as_str(),
            "papo-test-unwind-after-screen-open",
            "injected capture opener unwind after the native graph entered Playing"
        );
        Ok(capture)
    }

    /// The source has given a frame since it opened.
    pub fn flowed(&self) -> bool {
        self.flowed.load(Ordering::Acquire)
    }

    pub fn owns(&self, source: &gst::Object) -> bool {
        source == self.pipeline.upcast_ref::<gst::Object>()
            || source.has_as_ancestor(&self.pipeline)
    }

    fn attached(&self) -> std::sync::MutexGuard<'_, Option<app::AppSrc>> {
        self.input.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for ScreenCapture {
    fn drop(&mut self) {
        if let Some(bus) = self.pipeline.bus() {
            bus.unset_sync_handler();
        }
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

impl Feed for ScreenCapture {
    fn feeding(&self) -> bool {
        self.attached().is_some()
    }

    fn feed(&mut self, _graph: &gst::Pipeline, input: &app::AppSrc) -> MediaResult<()> {
        *self.attached() = Some(input.clone());
        Ok(())
    }

    async fn starve(&mut self) {
        // Taking the lock waits for a push under way; pushes never block (the line's input is
        // leaky).
        self.attached().take();
    }

    fn caps(&self) -> Option<gst::Caps> {
        // Each frame brings its own: the shared window's size changes.
        None
    }
}

/// Screen pixels are square, whatever the stream says: KWin's says 1/2147483647 (unset), which no
/// scaler can turn square (measured: "integer overflow"). The caps the source announces through
/// `pad` are corrected, never those it is asked for: asked for square pixels, it finds no format
/// it can give (measured: "target not found").
fn square_pixels(pad: &gst::Pad) {
    pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, |_, info| {
        let Some(gst::PadProbeData::Event(event)) = &info.data else {
            return gst::PadProbeReturn::Ok;
        };
        let gst::EventView::Caps(announced) = event.view() else {
            return gst::PadProbeReturn::Ok;
        };
        let mut caps = announced.caps_owned();
        for structure in caps.make_mut().iter_mut() {
            structure.set("pixel-aspect-ratio", gst::Fraction::new(1, 1));
        }
        info.data = Some(gst::PadProbeData::Event(gst::event::Caps::new(&caps)));
        gst::PadProbeReturn::Ok
    });
}

/// The capture's end: each frame goes to the attached input with its caps, restamped there; its
/// end of stream is told as `Event::ScreenEnded(serial)`.
fn sink(
    input: Arc<Mutex<Option<app::AppSrc>>>,
    flowed: Arc<AtomicBool>,
    events: EventQueue,
    serial: u64,
    cancelled: Arc<AtomicBool>,
) -> app::AppSink {
    app::AppSink::builder()
        .sync(false)
        .async_(false)
        .max_buffers(1)
        .drop(true)
        .callbacks(
            app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Flushing)?;
                    flowed.store(true, Ordering::Release);
                    let attached = input.lock().unwrap_or_else(PoisonError::into_inner);
                    let Some(input) = attached.as_ref() else {
                        return Ok(gst::FlowSuccess::Ok);
                    };
                    let mut buffer = sample.buffer_owned().ok_or(gst::FlowError::Error)?;
                    // The send line stamps frames on arrival, so a new source continues its
                    // timeline.
                    let writable = buffer.make_mut();
                    writable.set_pts(None);
                    writable.set_dts(None);
                    let caps = sample.caps_owned();
                    let restamped = gst::Sample::builder()
                        .buffer(&buffer)
                        .caps_if_some(caps.as_ref())
                        .build();
                    input.push_sample(&restamped)
                })
                .eos(move |_| {
                    if !cancelled.load(Ordering::Acquire) {
                        events.push(Event::ScreenEnded(serial));
                    }
                })
                .build(),
        )
        .build()
}
