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
    pipeline::{Branch, MediaResult, PadProbe, RequestedPad, element, filter, queue},
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
use papo_sdk::{CameraFailure, MediaFatalError, VideoDestination};
use std::sync::Arc;

/// The size and rate the camera is captured at, and published at for now.
const WIDTH_PX: i32 = 640;
const HEIGHT_PX: i32 = 360;
const FRAMES_PER_SECOND: i32 = 30;

/// The camera's frames as captured for a call, in `format`.
pub(crate) fn raw_caps(format: &str) -> gst::Caps {
    gst::Caps::builder("video/x-raw")
        .field("format", format)
        .field("width", WIDTH_PX)
        .field("height", HEIGHT_PX)
        .field("framerate", gst::Fraction::new(FRAMES_PER_SECOND, 1))
        .build()
}

// Fields drop in order: the arms leave the tee before the capture stops.
pub(crate) struct CameraCapture {
    publish: Option<Arm>,
    preview: Option<PreviewArm>,
    tee: gst::Element,
    branch: Branch,
}

/// A branch fed from one of the tee's pads; the branch goes before its pad is released.
struct Arm {
    branch: Branch,
    pad: RequestedPad,
}

struct PreviewArm {
    arm: Arm,
    destination: Arc<dyn VideoDestination>,
}

impl CameraCapture {
    /// Opens `source` and starts capturing `raw` frames. A source that can't be opened fails
    /// as [`CameraFailure::Busy`] when another application holds it.
    pub fn open(
        graph: &gst::Pipeline,
        source: gst::Element,
        raw: &gst::Caps,
    ) -> Result<Self, CameraFailure> {
        let tee = element("tee").map_err(|_| CameraFailure::Unavailable)?;
        tee.set_property("allow-not-linked", true);
        let chain = || -> MediaResult<Vec<gst::Element>> {
            Ok(vec![
                source.clone(),
                queue(2, 0)?,
                element("videoconvert")?,
                element("videoscale")?,
                element("videorate")?,
                filter(raw)?,
                tee.clone(),
            ])
        };
        let elements = chain().map_err(|_| CameraFailure::Unavailable)?;
        open_device(&source)?;
        let branch =
            Branch::attach(graph, elements, None, None).map_err(|_| CameraFailure::Unavailable)?;
        Ok(Self {
            publish: None,
            preview: None,
            tee,
            branch,
        })
    }

    pub fn publishing(&self) -> bool {
        self.publish.is_some()
    }

    /// Starts handing frames to `input`, the send line's; nothing if it already does.
    pub fn publish_to(&mut self, graph: &gst::Pipeline, input: &app::AppSrc) -> MediaResult<()> {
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
        self.publish = Some(self.arm(graph, vec![sink.upcast()])?);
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
    pub async fn preview_to(
        &mut self,
        graph: &gst::Pipeline,
        destination: Arc<dyn VideoDestination>,
    ) -> MediaResult<()> {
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
            arm: self.arm(graph, elements)?,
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
        self.branch.owns(source)
            || self
                .publish
                .as_ref()
                .is_some_and(|arm| arm.branch.owns(source))
            || self
                .preview
                .as_ref()
                .is_some_and(|preview| preview.arm.branch.owns(source))
    }

    fn arm(&self, graph: &gst::Pipeline, elements: Vec<gst::Element>) -> MediaResult<Arm> {
        let pad = RequestedPad::new(&self.tee, "src_%u")?;
        let branch = Branch::attach(graph, elements, Some(&pad.pad), None)?;
        Ok(Arm { branch, pad })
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
