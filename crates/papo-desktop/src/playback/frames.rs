//! Decoded NV12 samples into `papo-call`'s packed frames, handed to each player's sink.
//!
//! Every player's frames are packed on the process's packer thread (`packer`): the planes are
//! copied once, straight from GStreamer's mapped buffer, by `papo-call`'s packing. Each player
//! keeps only its newest unpacked sample, so a packer that falls behind drops stale frames
//! instead of queueing them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use gstreamer as gst;
use gstreamer_video as gst_video;
use gstreamer_video::prelude::*;
use papo_call::{Nv12Planes, PackedNv12, VideoColour};

use super::FrameSink;
use crate::packer::{self, PackJob};

/// What a stream's caps say, read once until they change.
struct Format {
    caps: gst::Caps,
    info: gst_video::VideoInfo,
    colour: VideoColour,
}

/// One player's frames on their way to its sink.
pub(super) struct FrameRelay {
    /// The newest sample not packed yet.
    latest: Mutex<Option<gst::Sample>>,
    /// The relay waits on the packer's queue.
    queued: AtomicBool,
    /// Its pipeline was let go: a frame still on its way is dropped, so it never lands after
    /// the next player's on the same surface.
    closed: AtomicBool,
    format: Mutex<Option<Format>>,
    sink: Arc<dyn FrameSink>,
}

impl FrameRelay {
    /// A relay of frames to `sink`.
    pub(super) fn new(sink: Arc<dyn FrameSink>) -> Arc<FrameRelay> {
        Arc::new(FrameRelay {
            latest: Mutex::new(None),
            queued: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            format: Mutex::new(None),
            sink,
        })
    }

    /// Its pipeline was let go: no frame reaches the sink any more.
    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    /// `sample` is the newest frame: it replaces one not packed yet, and the packer is told.
    pub(super) fn offer(self: &Arc<Self>, sample: gst::Sample) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(sample);
        if !self.queued.swap(true, Ordering::AcqRel) {
            packer::queue(Arc::clone(self) as Arc<dyn PackJob>);
        }
    }

    /// `sample` (NV12) as a packed frame; `None` for a sample without NV12 planes.
    pub(super) fn pack(&self, sample: &gst::Sample) -> Option<PackedNv12> {
        let caps = sample.caps()?;
        let buffer = sample.buffer()?;
        let mut format = self.format.lock().unwrap_or_else(PoisonError::into_inner);
        if format
            .as_ref()
            .is_none_or(|known| known.caps.as_ref() != caps)
        {
            let info = gst_video::VideoInfo::from_caps(caps).ok()?;
            let colour = VideoColour::from_caps_string(&info.colorimetry().to_string());
            *format = Some(Format {
                caps: caps.to_owned(),
                info,
                colour,
            });
        }
        let format = format.as_ref()?;
        let mapped =
            gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &format.info).ok()?;
        let strides = mapped.plane_stride();
        let (Some(&y_stride), Some(&uv_stride)) = (strides.first(), strides.get(1)) else {
            return None;
        };
        let (Ok(y), Ok(uv)) = (mapped.plane_data(0), mapped.plane_data(1)) else {
            return None;
        };
        Nv12Planes {
            size_px: [format.info.width(), format.info.height()],
            planes: [y, uv],
            strides: [y_stride, uv_stride],
            colour: format.colour,
        }
        .pack()
        .ok()
    }
}

impl PackJob for FrameRelay {
    /// Packs the newest sample, if any, and hands it to the sink.
    fn pack_latest(&self) {
        self.queued.store(false, Ordering::Release);
        let sample = self
            .latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(frame) = sample.and_then(|sample| self.pack(&sample))
            && !self.closed.load(Ordering::Acquire)
        {
            self.sink.frame(frame);
        }
    }
}
