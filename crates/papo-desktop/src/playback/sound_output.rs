//! Where a player's sound ends: into an open call that takes it (`papo-call`'s
//! `LocalPlayback`, so the call's echo canceller hears it), else the player's own audio device;
//! and putting one sink in place of the other while the player runs. When to move, and the seek
//! that follows, are `gst_engine`'s.

use std::sync::Arc;

use gstreamer as gst;
use gstreamer::prelude::*;
use papo_call::{LocalPlayback, PlaybackRoute};

use super::PlaybackFailure;

/// Makes the player's own audio device's sink.
pub(super) type OwnDevice = Arc<dyn Fn() -> Result<gst::Element, PlaybackFailure> + Send + Sync>;

/// Where a player's sound can go: into the call `local` offers, else its own device.
#[derive(Clone)]
pub(super) struct SoundOutputs {
    pub(super) local: LocalPlayback,
    pub(super) own_device: OwnDevice,
}

impl SoundOutputs {
    /// The sink for the sound now, and where it goes.
    ///
    /// # Errors
    /// The own device's sink is missing.
    pub(super) fn sink(&self) -> Result<(PlaybackRoute, gst::Element), PlaybackFailure> {
        match self.local.call_sink() {
            Some(through_call) => Ok(through_call),
            None => Ok((PlaybackRoute::OWN_DEVICE, (self.own_device)()?)),
        }
    }
}

/// The end of a player's sound: its sink, what feeds it, and where it goes.
pub(super) struct SoundOutput {
    pub(super) feed: gst::Element,
    pub(super) sink: gst::Element,
    pub(super) route: PlaybackRoute,
}

impl SoundOutput {
    /// Puts `sink` in place of the sink, in `pipeline`, for `route`. The old sink stops before
    /// the new one is linked, so the two never play at once, and the sound is held before them
    /// meanwhile, so none reaches an unlinked pad (an error that would end the player). The
    /// sound's branch is left stopped by the old sink's stop: a flushing seek starts it again.
    ///
    /// # Errors
    /// The new sink can't be linked or started.
    pub(super) fn replace(
        &mut self,
        pipeline: &gst::Pipeline,
        route: PlaybackRoute,
        sink: gst::Element,
    ) -> Result<(), PlaybackFailure> {
        let held_pad = self
            .feed
            .static_pad("src")
            .ok_or(PlaybackFailure::Unavailable)?;
        let held = held_pad.add_probe(gst::PadProbeType::BLOCK_DOWNSTREAM, |_, _| {
            gst::PadProbeReturn::Ok
        });
        let swapped = self.swap(pipeline, route, sink);
        if let Some(held) = held {
            held_pad.remove_probe(held);
        }
        swapped
    }

    fn swap(
        &mut self,
        pipeline: &gst::Pipeline,
        route: PlaybackRoute,
        sink: gst::Element,
    ) -> Result<(), PlaybackFailure> {
        let old = std::mem::replace(&mut self.sink, sink);
        self.route = route;
        // Locked first, so the pipeline's own state changes leave it stopped until it is gone.
        old.set_locked_state(true);
        let _ = old.set_state(gst::State::Null);
        self.feed.unlink(&old);
        let _ = pipeline.remove(&old);
        let new = &self.sink;
        pipeline
            .add(new)
            .map_err(|_| PlaybackFailure::Unavailable)?;
        self.feed
            .link(new)
            .map_err(|_| PlaybackFailure::Unavailable)?;
        new.sync_state_with_parent()
            .map_err(|_| PlaybackFailure::Unavailable)?;
        Ok(())
    }
}
