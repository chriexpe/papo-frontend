//! One open camera: its source, converted once into the call's raw video, and a tee that hands
//! each frame to whoever takes it now, through an arm of its own: the send line, the local
//! preview, or both. Arms come and go without touching the capture or each other.
//!
//! Neither arm can hold the capture up. The send arm only hands each frame to the send line's
//! `appsrc`, which drops its oldest when full; the preview arm starts with a one-frame leaky
//! queue, so its conversion and copy run on its own thread and a slow presenter loses frames,
//! never time. The preview's destination keeps only the newest frame (`cpu_video.rs`).
//!
//! Opening tells a busy camera from a missing one. What should be open, and when, is
//! `camera.rs`'s; this module knows no call.

use crate::{
    cpu_video::CpuVideoDestination,
    diagnostics,
    graph_events::{Event, EventQueue},
    pipeline::{Branch, MediaResult, PadProbe, RequestedPad, element, filter, queue},
    send_rate::Size,
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
use papo_sdk::{CameraFailure, MediaFatalError, VideoDestination};
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

/// Bus monitoring wired into an isolated [`CameraCapture`] pipeline before transitioning to
/// `Playing`, tagged by opening `serial` and gated by `cancelled`.
pub(crate) struct CameraMonitor {
    pub events: EventQueue,
    pub serial: u64,
    pub cancelled: Arc<AtomicBool>,
}

/// The largest the camera is captured at: the top of the send ladder (`send_rate.rs`). A larger
/// source is scaled down to fit, keeping its shape; a smaller one is never scaled up.
const LARGEST: Size = Size {
    width_px: 1280,
    height_px: 720,
};
/// For a source whose sizes can't be read.
const FALLBACK: Size = Size {
    width_px: 640,
    height_px: 360,
};
const FRAMES_PER_SECOND: i32 = 30;

/// The camera's frames as captured for a call: `format` at `size`.
pub(crate) fn raw_caps(format: &str, size: Size) -> gst::Caps {
    gst::Caps::builder("video/x-raw")
        .field("format", format)
        .field("width", i32::try_from(size.width_px).unwrap_or(i32::MAX))
        .field("height", i32::try_from(size.height_px).unwrap_or(i32::MAX))
        .field("framerate", gst::Fraction::new(FRAMES_PER_SECOND, 1))
        .build()
}

// Runs in its own isolated `gst::Pipeline` so opening (`NULL -> READY -> PAUSED -> PLAYING`)
// executes completely off the call engine's command loop and a capture blocked in `READY -> PAUSED`
// can never stall Stop/Leave or pipeline teardown.
pub(crate) struct CameraCapture {
    publish: Option<Arm>,
    preview: Option<PreviewArm>,
    tee: gst::Element,
    /// What the capture puts out.
    raw: gst::Caps,
    size: Size,
    pipeline: gst::Pipeline,
}

/// A branch fed from one of the tee's pads; the branch goes before its pad is released.
struct Arm {
    _branch: Branch,
    pad: RequestedPad,
}

struct PreviewArm {
    arm: Arm,
    destination: Arc<dyn VideoDestination>,
}

impl CameraCapture {
    /// Opens `source` and starts capturing it in `format` inside an isolated pipeline (`NULL ->
    /// READY -> PAUSED -> PLAYING`), at the largest size it offers up to [`LARGEST`]. Runs
    /// completely off the call engine loop. A source that can't be opened fails as
    /// [`CameraFailure::Busy`] when another application holds it.
    pub fn open(
        source: gst::Element,
        format: &str,
        monitor: Option<CameraMonitor>,
    ) -> Result<Self, CameraFailure> {
        open_device(&source)?;
        let size = capture_size(&source);
        let raw = raw_caps(format, size);
        let pipeline = gst::Pipeline::new();
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));
        let tee = element("tee").map_err(|_| {
            let _ = source.set_state(gst::State::Null);
            CameraFailure::Unavailable
        })?;
        tee.set_property("allow-not-linked", true);
        let chain = || -> MediaResult<Vec<gst::Element>> {
            Ok(vec![
                source.clone(),
                queue(2, 0)?,
                element("videoconvert")?,
                element("videoscale")?,
                element("videorate")?,
                filter(&raw)?,
                tee.clone(),
            ])
        };
        let Ok(elements) = chain() else {
            let _ = source.set_state(gst::State::Null);
            return Err(CameraFailure::Unavailable);
        };
        for el in &elements {
            if pipeline.add(el).is_err() {
                let _ = pipeline.set_state(gst::State::Null);
                let _ = source.set_state(gst::State::Null);
                return Err(CameraFailure::Unavailable);
            }
        }
        if gst::Element::link_many(&elements).is_err() {
            let _ = pipeline.set_state(gst::State::Null);
            return Err(CameraFailure::Unavailable);
        }
        let first_error = Arc::new(Mutex::new(None::<CameraFailure>));
        // Install error monitoring before `Playing` so early startup or streaming-thread errors
        // cannot be dropped before the engine receives `CameraOpened`.
        if let Some(monitor) = monitor
            && let Some(bus) = pipeline.bus()
        {
            let recorded = Arc::clone(&first_error);
            let reported = AtomicBool::new(false);
            bus.set_sync_handler(move |_, message| {
                if let gst::MessageView::Error(error) = message.view() {
                    diagnostics::graph_error(error);
                    let failure = failure_of(&error.error());
                    let mut slot = recorded.lock().unwrap_or_else(PoisonError::into_inner);
                    slot.get_or_insert(failure);
                    drop(slot);
                    if !monitor.cancelled.load(Ordering::Acquire)
                        && !reported.swap(true, Ordering::AcqRel)
                    {
                        monitor.events.push(Event::CameraCaptureFailed {
                            serial: monitor.serial,
                            failure,
                        });
                    }
                }
                gst::BusSyncReply::Drop
            });
        }
        if pipeline.set_state(gst::State::Playing).is_err() {
            let recorded = *first_error.lock().unwrap_or_else(PoisonError::into_inner);
            let failure = recorded
                .or_else(|| {
                    pipeline.bus().and_then(|bus| {
                        let mut found = None;
                        while let Some(message) = bus.pop() {
                            if let gst::MessageView::Error(error) = message.view() {
                                found = Some(failure_of(&error.error()));
                            }
                        }
                        found
                    })
                })
                .unwrap_or(CameraFailure::Unavailable);
            if let Some(bus) = pipeline.bus() {
                bus.unset_sync_handler();
            }
            let _ = pipeline.set_state(gst::State::Null);
            return Err(failure);
        }
        Ok(Self {
            publish: None,
            preview: None,
            tee,
            raw,
            size,
            pipeline,
        })
    }

    /// The capture pipeline's bus (used by standalone `Test camera` when no `EventQueue` is set).
    pub fn bus(&self) -> Option<gst::Bus> {
        self.pipeline.bus()
    }

    /// What the capture puts out: its format, size and rate.
    pub fn caps(&self) -> &gst::Caps {
        &self.raw
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn publishing(&self) -> bool {
        self.publish.is_some()
    }

    /// Starts handing frames to `input`, the send line's; nothing if it already does.
    pub fn publish_to(&mut self, input: &app::AppSrc) -> MediaResult<()> {
        if self.publish.is_some() {
            return Ok(());
        }
        let input = input.clone();
        let sink = app::AppSink::builder()
            .sync(false)
            .async_(false)
            .max_buffers(1)
            .drop(true)
            .callbacks(
                app::AppSinkCallbacks::builder()
                    .new_sample(move |sink| {
                        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Flushing)?;
                        let mut buffer = sample.buffer_owned().ok_or(gst::FlowError::Error)?;
                        // The send line stamps frames on arrival, so a new capture continues
                        // its timeline.
                        let writable = buffer.make_mut();
                        writable.set_pts(None);
                        writable.set_dts(None);
                        input.push_buffer(buffer)
                    })
                    .build(),
            )
            .build();
        self.publish = Some(self.arm(vec![sink.upcast()])?);
        Ok(())
    }

    /// Stops handing frames to the send line, once the tee isn't pushing to it.
    pub async fn stop_publishing(&mut self) {
        if let Some(arm) = self.publish.take() {
            arm.leave().await;
        }
    }

    /// Shows the capture in `destination`, replacing any other. Earlier frames and leases of
    /// that destination stop being current. Fails for a destination this engine can't fill
    /// (the camera keeps only those it can).
    pub async fn preview_to(&mut self, destination: Arc<dyn VideoDestination>) -> MediaResult<()> {
        if self
            .preview
            .as_ref()
            .is_some_and(|preview| Arc::ptr_eq(&preview.destination, &destination))
        {
            return Ok(());
        }
        self.stop_preview().await;
        let cpu = CpuVideoDestination::of(destination.as_ref()).ok_or(MediaFatalError::Internal)?;
        let generation = cpu.reset();
        let delivered = Arc::clone(&destination);
        let sink = app::AppSink::builder()
            .sync(false)
            .async_(false)
            .max_buffers(1)
            .drop(true)
            .callbacks(
                app::AppSinkCallbacks::builder()
                    .new_sample(move |sink| {
                        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Flushing)?;
                        if let Some(cpu) = CpuVideoDestination::of(delivered.as_ref()) {
                            cpu.put(generation, &sample);
                        }
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            )
            .build();
        // The destination takes NV12; a capture already in NV12 passes through unconverted.
        let nv12 = gst::Caps::builder("video/x-raw")
            .field("format", "NV12")
            .build();
        let elements = vec![
            queue(1, 0)?,
            element("videoconvert")?,
            filter(&nv12)?,
            sink.upcast(),
        ];
        self.preview = Some(PreviewArm {
            arm: self.arm(elements)?,
            destination,
        });
        Ok(())
    }

    /// Stops the preview, once the tee isn't pushing to it. Its destination is not revoked:
    /// that is its binding's to do.
    pub async fn stop_preview(&mut self) {
        if let Some(preview) = self.preview.take() {
            preview.arm.leave().await;
        }
    }

    pub fn owns(&self, source: &gst::Object) -> bool {
        source == self.pipeline.upcast_ref::<gst::Object>()
            || source.has_as_ancestor(&self.pipeline)
    }

    fn arm(&self, elements: Vec<gst::Element>) -> MediaResult<Arm> {
        let pad = RequestedPad::new(&self.tee, "src_%u")?;
        let branch = Branch::attach(&self.pipeline, elements, Some(&pad.pad), None)?;
        Ok(Arm {
            _branch: branch,
            pad,
        })
    }
}

impl Drop for CameraCapture {
    fn drop(&mut self) {
        self.publish = None;
        self.preview = None;
        if let Some(bus) = self.pipeline.bus() {
            bus.unset_sync_handler();
        }
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

impl Arm {
    /// Detaches between two pushes, so no frame is cut off mid-way through the arm.
    async fn leave(self) {
        // A capture that stalled leaves the pad idle, so this waits only for a push under way;
        // if it never ends, the arm goes anyway.
        let _idle = PadProbe::idle(&self.pad.pad).await;
        drop(self);
    }
}

/// Opens the camera device before it joins the graph, so a failure is read here with its
/// reason: the graph's bus would report it only after the branch was gone. Leaves `source`
/// ready (open) on success, stopped on failure.
fn open_device(source: &gst::Element) -> Result<(), CameraFailure> {
    let bus = gst::Bus::new();
    source.set_bus(Some(&bus));
    let opened = source.set_state(gst::State::Ready).is_ok();
    // Joining the graph gives it the graph's bus.
    source.set_bus(None);
    if opened {
        return Ok(());
    }
    let _ = source.set_state(gst::State::Null);
    let failure = bus
        .iter()
        .find_map(|message| match message.view() {
            gst::MessageView::Error(error) => Some(failure_of(&error.error())),
            _ => None,
        })
        .unwrap_or(CameraFailure::Unavailable);
    Err(failure)
}

/// The size to capture an open `source` at: the largest it offers as raw video at 30 frames a
/// second or more, fitted within [`LARGEST`] with its shape kept; [`FALLBACK`] when its sizes
/// can't be read.
fn capture_size(source: &gst::Element) -> Size {
    let offered = source
        .static_pad("src")
        .and_then(|pad| largest_live(&pad.query_caps(None)));
    let Some((width_px, height_px)) = offered else {
        return FALLBACK;
    };
    fit(Size {
        width_px,
        height_px,
    })
}

/// The largest size `caps` offers as raw video at 30 frames a second or more. The capture takes
/// raw frames (no decoder), and a camera often offers its larger sizes only compressed or at a
/// few frames a second, which would be duplicated up to the call's rate.
fn largest_live(caps: &gst::CapsRef) -> Option<(u32, u32)> {
    let live = gst::Caps::builder("video/x-raw")
        .field(
            "framerate",
            gst::FractionRange::new(gst::Fraction::new(30, 1), gst::Fraction::new(1000, 1)),
        )
        .build();
    caps.iter()
        .filter(|fields| fields.name() == "video/x-raw")
        .filter(|fields| gst::Caps::from_iter([(*fields).to_owned()]).can_intersect(&live))
        .filter_map(|fields| Some((largest(fields, "width")?, largest(fields, "height")?)))
        .max_by_key(|(width, height)| u64::from(*width) * u64::from(*height))
}

/// The largest value a caps field allows: a fixed value or a range's top.
fn largest(fields: &gst::StructureRef, name: &str) -> Option<u32> {
    let value = fields.get::<i32>(name).ok().or_else(|| {
        fields
            .get::<gst::IntRange<i32>>(name)
            .ok()
            .map(|range| range.max())
    })?;
    u32::try_from(value).ok().filter(|value| *value > 0)
}

/// `size` scaled down to fit within [`LARGEST`], keeping its shape, with even sides.
fn fit(size: Size) -> Size {
    let scale = f64::min(
        f64::from(LARGEST.width_px) / f64::from(size.width_px),
        f64::from(LARGEST.height_px) / f64::from(size.height_px),
    )
    .min(1.0);
    let side = |value: u32| {
        // Positive and no larger than the source's side.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let scaled = (f64::from(value) * scale).round() as u32;
        (scaled & !1).max(2)
    };
    Size {
        width_px: side(size.width_px),
        height_px: side(size.height_px),
    }
}

/// What a camera's error means to the person: busy when another application holds it.
pub(crate) fn failure_of(error: &gst::glib::Error) -> CameraFailure {
    if error.kind::<gst::ResourceError>() == Some(gst::ResourceError::Busy) {
        CameraFailure::Busy
    } else {
        CameraFailure::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_source_is_fitted_and_a_small_one_kept() {
        let size = |width_px, height_px| Size {
            width_px,
            height_px,
        };
        assert_eq!(fit(size(1920, 1080)), size(1280, 720));
        assert_eq!(fit(size(1600, 1200)), size(960, 720));
        assert_eq!(fit(size(640, 480)), size(640, 480));
        assert_eq!(fit(size(1280, 720)), size(1280, 720));
    }

    /// A webcam's offer (as `v4l2src` reports a common one): 1080p only as MJPEG, 720p raw at
    /// 10 frames a second, 480p raw at 30.
    #[test]
    fn the_capture_takes_the_largest_raw_size_at_the_call_s_rate() {
        crate::init_gstreamer().unwrap();
        let offer = |name: &str, width: i32, height: i32, rate: i32| {
            gst::Structure::builder(name)
                .field("width", width)
                .field("height", height)
                .field("framerate", gst::Fraction::new(rate, 1))
                .build()
        };
        let caps = gst::Caps::from_iter([
            offer("image/jpeg", 1920, 1080, 30),
            offer("video/x-raw", 1280, 720, 10),
            offer("video/x-raw", 640, 480, 30),
        ]);
        assert_eq!(largest_live(&caps), Some((640, 480)));
        let any_rate = gst::Caps::builder("video/x-raw")
            .field("width", gst::IntRange::new(1, 1920))
            .field("height", gst::IntRange::new(1, 1080))
            .build();
        assert_eq!(largest_live(&any_rate), Some((1920, 1080)));
        let compressed_only = gst::Caps::from_iter([offer("image/jpeg", 1920, 1080, 30)]);
        assert_eq!(largest_live(&compressed_only), None);
    }

    #[test]
    fn only_a_busy_resource_reads_as_busy() {
        crate::init_gstreamer().unwrap();
        let busy = gst::glib::Error::new(gst::ResourceError::Busy, "held");
        let missing = gst::glib::Error::new(gst::ResourceError::NotFound, "gone");
        let stream = gst::glib::Error::new(gst::StreamError::Failed, "broken");
        assert_eq!(failure_of(&busy), CameraFailure::Busy);
        assert_eq!(failure_of(&missing), CameraFailure::Unavailable);
        assert_eq!(failure_of(&stream), CameraFailure::Unavailable);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_device_that_fails_to_open_says_why() {
        crate::init_gstreamer().unwrap();
        // No such device on any host: opening fails, and not as busy.
        let source = element("v4l2src").unwrap();
        source.set_property("device", "/dev/papo-no-such-camera");
        assert_eq!(open_device(&source), Err(CameraFailure::Unavailable));
        assert_eq!(source.current_state(), gst::State::Null);
    }
}
