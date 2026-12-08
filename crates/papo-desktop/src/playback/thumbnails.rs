//! Frames of a video at chosen times, for the editor's strip (`docs/design.md` §14.10, the
//! video editor): a probe's pipeline (no sound decoded, software decoders only), paused, sought
//! to each time in turn on its nearest keyframe (quick, and close enough for a strip), each
//! frame packed and handed over as it is decoded. Blocking: the caller runs it off the UI
//! thread, and stops it once the editor closes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};

use gstreamer as gst;
use gstreamer::prelude::*;

use super::frames::FrameRelay;
use super::gst_engine::init;
use super::pipeline::{self, Mode};
use super::probe::{NoSink, preroll, wait_until_settled};
use super::{ByteSource, PackedNv12, PlaybackFailure};

/// Reads the frames of `bytes` nearest `times_ms`, each fitted into `box_px`, handing each to
/// `each` with its index as it is decoded. Stops early once `stop` is set.
pub(super) fn thumbnails(
    bytes: Arc<dyn ByteSource>,
    times_ms: &[u64],
    box_px: [u32; 2],
    each: &(dyn Fn(usize, PackedNv12) + Send + Sync),
    stop: &AtomicBool,
    reads: &tokio_util::sync::CancellationToken,
) -> Result<(), PlaybackFailure> {
    init()?;
    let bytes = Arc::new(super::source::PipelineSource {
        bytes,
        stopped: reads.clone(),
    });
    let graph = pipeline::build(bytes, Mode::Probe, Some(box_px), None, None)?;
    let read = read_each(&graph, times_ms, each, stop);
    reads.cancel();
    let _ = graph.pipeline.set_state(gst::State::Null);
    drop(graph);
    super::memory::return_freed_memory();
    read
}

fn read_each(
    graph: &pipeline::Graph,
    times_ms: &[u64],
    each: &(dyn Fn(usize, PackedNv12) + Send + Sync),
    stop: &AtomicBool,
) -> Result<(), PlaybackFailure> {
    preroll(graph)?;
    let appsink = graph
        .frames
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .ok_or(PlaybackFailure::Unsupported)?;
    let bus = graph.pipeline.bus().ok_or(PlaybackFailure::Unavailable)?;
    let relay = FrameRelay::new(Arc::new(NoSink));
    for (index, at_ms) in times_ms.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let flags = gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT | gst::SeekFlags::SNAP_NEAREST;
        if graph
            .pipeline
            .seek_simple(flags, gst::ClockTime::from_mseconds(*at_ms))
            .is_err()
        {
            continue;
        }
        wait_until_settled(&bus)?;
        if let Some(frame) = appsink
            .pull_preroll()
            .ok()
            .and_then(|sample| relay.pack(&sample))
        {
            each(index, frame);
        }
    }
    Ok(())
}
