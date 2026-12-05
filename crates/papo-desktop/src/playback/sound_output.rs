//! Where a player's sound ends: into an open call that takes it (`papo-call`'s
//! `LocalPlayback`, so the call's echo canceller hears it), else the player's own audio device;
//! and putting one sink in place of the other while the player runs. A call that couldn't take a
//! player's sound is never offered it again; the next call is. A muted player stays out of a
//! call it isn't in: it would feed the call silence, and moving it costs a flushing seek, so
//! calls starting and ending leave muted autoplays alone. When to move, and the seek that
//! follows, are `gst_engine`'s.

use std::sync::{Arc, Mutex, PoisonError};

use gstreamer as gst;
use gstreamer::prelude::*;
use papo_call::{LocalPlayback, PlaybackRoute, PlaybackWatch};

use super::PlaybackFailure;

/// Makes the player's own audio device's sink.
pub(super) type OwnDevice = Arc<dyn Fn() -> Result<gst::Element, PlaybackFailure> + Send + Sync>;

/// Where a player's sound can go: into the call `local` offers, else its own device.
#[derive(Clone)]
pub(super) struct SoundOutputs {
    local: LocalPlayback,
    own_device: OwnDevice,
    /// The call that couldn't take this player's sound.
    refused: Arc<Mutex<Option<PlaybackRoute>>>,
}

impl SoundOutputs {
    pub(super) fn new(local: LocalPlayback, own_device: OwnDevice) -> SoundOutputs {
        SoundOutputs {
            local,
            own_device,
            refused: Arc::default(),
        }
    }

    /// The same outputs for a new player, which no call has refused.
    pub(super) fn for_player(&self) -> SoundOutputs {
        SoundOutputs::new(self.local.clone(), Arc::clone(&self.own_device))
    }

    /// Tells `changed` when the calls offered change, while the watch lives.
    pub(super) fn watch(&self, changed: impl Fn() + Send + Sync + 'static) -> PlaybackWatch {
        self.local.watch(changed)
    }

    /// Where the sound should go now: through the call offered, unless it refused this player.
    pub(super) fn route(&self) -> PlaybackRoute {
        let route = self.local.route();
        if Some(route) == *self.lock_refused() {
            PlaybackRoute::OWN_DEVICE
        } else {
            route
        }
    }

    /// `route`'s call couldn't take the sound: the player's own device takes it from now on,
    /// until another call is offered.
    pub(super) fn refuse(&self, route: PlaybackRoute) {
        if route.through_call() {
            *self.lock_refused() = Some(route);
        }
    }

    /// Where a sound now at `current` belongs: where [`SoundOutputs::route`] says, except that a
    /// `muted` one never moves into a call. It stays in the call it is in while that call is
    /// offered, and goes to its own device otherwise.
    pub(super) fn route_from(&self, current: PlaybackRoute, muted: bool) -> PlaybackRoute {
        let route = self.route();
        if muted && current != route {
            PlaybackRoute::OWN_DEVICE
        } else {
            route
        }
    }

    /// The sink for the sound now, and where it goes: the player's own device while `muted`.
    ///
    /// # Errors
    /// The own device's sink is missing.
    pub(super) fn sink(
        &self,
        muted: bool,
    ) -> Result<(PlaybackRoute, gst::Element), PlaybackFailure> {
        let through_call = (!muted)
            .then(|| self.local.call_sink())
            .flatten()
            .filter(|(route, _)| Some(*route) != *self.lock_refused());
        match through_call {
            Some(through_call) => Ok(through_call),
            None => Ok((PlaybackRoute::OWN_DEVICE, (self.own_device)()?)),
        }
    }

    fn lock_refused(&self) -> std::sync::MutexGuard<'_, Option<PlaybackRoute>> {
        self.refused.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The end of a player's sound: its sink, what feeds it, and where it goes.
pub(super) struct SoundOutput {
    pub(super) feed: gst::Element,
    pub(super) sink: gst::Element,
    pub(super) route: PlaybackRoute,
}

impl SoundOutput {
    /// Puts `sink` in place of the sink, in `pipeline`, for `route`, returning the system-clock
    /// time right after the old sink reached `Null` (no further audio can render from it). The old
    /// sink stops before the new one is linked, so the two never play at once, and the sound is
    /// held before them meanwhile, so none reaches an unlinked pad (an error that would end the
    /// player). The sound's branch is left stopped by the old sink's stop: a flushing seek starts
    /// it again.
    ///
    /// # Errors
    /// The new sink can't be linked or started.
    pub(super) fn replace(
        &mut self,
        pipeline: &gst::Pipeline,
        route: PlaybackRoute,
        sink: gst::Element,
    ) -> Result<gst::ClockTime, PlaybackFailure> {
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
    ) -> Result<gst::ClockTime, PlaybackFailure> {
        let old = std::mem::replace(&mut self.sink, sink);
        self.route = route;
        // Locked first, so the pipeline's own state changes leave it stopped until it is gone.
        old.set_locked_state(true);
        let _ = old.set_state(gst::State::Null);
        let stopped_at = gst::SystemClock::obtain().time();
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
        Ok(stopped_at)
    }
}
