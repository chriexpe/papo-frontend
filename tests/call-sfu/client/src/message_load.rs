//! A message video playing beside the call, as the desktop plays one: decoded in software
//! (message playback skips hardware decoders), paced on the clock, and its frames packed on the
//! same packer thread through a presenter of its own. Load for the Rune presenter proof.

use super::Result;
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
use papo_call::CpuVideoDestination;
use papo_desktop::call_video::CallVideo;
use papo_sdk::{Uuid, VideoDestinationId, VideoKind, VideoTarget};
use std::{path::Path, sync::Arc};

/// The playing clip; dropping it stops it.
pub(super) struct MessageLoad {
    pipeline: gst::Pipeline,
}

impl Drop for MessageLoad {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Starts `clip` (H.264 in Matroska) and returns it with the presenter drawing it.
pub(super) fn start(clip: &Path) -> Result<(MessageLoad, CallVideo)> {
    let destination = Arc::new(CpuVideoDestination::new(
        VideoDestinationId::from_raw(8_000),
        VideoTarget {
            participant: Uuid::nil(),
            kind: VideoKind::Camera,
        },
    ));
    let route = destination.start_route();
    let pipeline = gst::parse::launch(&format!(
        "filesrc location=\"{}\" ! matroskademux ! h264parse ! openh264dec ! videoconvert \
         ! video/x-raw,format=NV12 ! appsink name=frames sync=true max-buffers=1 drop=true",
        clip.display()
    ))?
    .downcast::<gst::Pipeline>()
    .map_err(|_| "the playback isn't a pipeline")?;
    let sink = pipeline
        .by_name("frames")
        .and_then(|sink| sink.downcast::<app::AppSink>().ok())
        .ok_or("the playback has no frame sink")?;
    let fed = Arc::clone(&destination);
    sink.set_callbacks(
        app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Flushing)?;
                fed.offer(route, &sample);
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let video = CallVideo::new(destination);
    pipeline.set_state(gst::State::Playing)?;
    Ok((MessageLoad { pipeline }, video))
}
