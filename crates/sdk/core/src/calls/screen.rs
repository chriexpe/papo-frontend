//! The person's shared screen: which source is shared (the host's, opened after the person
//! chose it), the request that shared it, whether the server announces it, and how a share ends.
//! Capturing and sending it is the media engine's; telling the server is `publishing.rs`'s, with
//! the offer that publishes it; choosing the screen is the host's.
//!
//! The SDK holds the source while the share is asked for and lets go of it when the share
//! stops, is replaced, ends or fails, and when the call ends; the engine holds it while it
//! captures. The host releases it once both let go ([`ScreenSource`]), so a share never outlives
//! its call. The engine names the request a share ended under, so the end of an earlier share
//! never stops a later one.

use std::sync::Arc;

use super::{
    controls::control_attempt,
    coordinator::{CoordinatorState, SessionCalls, SideEffects},
    handle::CallHandle,
    media_port::MediaCommand,
    model::{CallError, CallWarning},
    screen_share::{ScreenShareEnd, ScreenSource, ScreenTransmission},
};

/// The attempt's share.
#[derive(Default)]
pub(crate) struct ScreenShareState {
    /// The host's source, while a share is asked for.
    source: Option<Arc<dyn ScreenSource>>,
    /// The latest `MediaCommand::SetScreenShare` request; `0` before any.
    request: u64,
    /// What the engine last said of the current share.
    transmission: Option<ScreenTransmission>,
    /// The server's `screen_sharing` for this peer as last told to the engine.
    announced: bool,
}

impl ScreenShareState {
    /// The call ended: nothing is shared any more. Returns the source to let go of, outside the
    /// lock.
    pub(crate) fn end(&mut self) -> Option<Arc<dyn ScreenSource>> {
        std::mem::take(self).source
    }

    /// What the snapshot shows: `None` while nothing is shared.
    pub(crate) fn transmission(&self) -> Option<ScreenTransmission> {
        self.source
            .as_ref()
            .map(|_| self.transmission.unwrap_or(ScreenTransmission::Starting))
    }

    /// The source to hand an engine that starts after the share was asked for, with its request.
    pub(crate) fn current(&self) -> Option<(Arc<dyn ScreenSource>, u64)> {
        self.source
            .as_ref()
            .map(|source| (Arc::clone(source), self.request))
    }
}

impl CallHandle {
    /// Shares `source`, a screen or window the host opened after the person chose it, replacing
    /// any screen shared before. The server hears of it with the offer that publishes it, once
    /// its first frame is encoded; others see it once the server receives it
    /// (`CallSnapshot::screen_share` goes from `Starting` to `Sending`).
    ///
    /// The share stops when the person stops it ([`Self::stop_screen_share`]), when the source
    /// ends (the system's own stop, a closed window: no warning), when it can't be sent
    /// (`CallWarning::ScreenShareFailed`), and with the call. Each way, the SDK lets go of
    /// `source`.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended; `source` is let go.
    pub fn start_screen_share(&self, source: Arc<dyn ScreenSource>) -> Result<(), CallError> {
        set_screen_share(self, Some(source))
    }

    /// Stops sharing the screen, if one is shared; the SDK lets go of its source.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn stop_screen_share(&self) -> Result<(), CallError> {
        set_screen_share(self, None)
    }
}

fn set_screen_share(
    handle: &CallHandle,
    source: Option<Arc<dyn ScreenSource>>,
) -> Result<(), CallError> {
    control_attempt(
        &handle.calls,
        handle.attempt,
        &handle.runtime,
        |this, guard, effects| {
            let active = guard.active.as_mut().ok_or(CallError::Ended)?;
            if source.is_none() && active.screen.source.is_none() {
                return Ok(());
            }
            let share = &mut active.screen;
            share.request = share.request.saturating_add(1);
            if let Some(previous) = std::mem::replace(&mut share.source, source.clone()) {
                effects.release_screens.push(previous);
            }
            share.transmission = None;
            let request = share.request;
            if source.is_some() {
                active.clear_warning(CallWarning::ScreenShareFailed);
            }
            SessionCalls::enqueue_media_locked(
                guard,
                MediaCommand::SetScreenShare { source, request },
                effects,
            );
            this.publish_active_locked(guard);
            Ok(())
        },
    )
}

impl SessionCalls {
    /// The engine ended the share of `request`: if that is still the current share, it stops
    /// here too, with a warning when it failed.
    pub(crate) fn apply_screen_share_ended_locked(
        &self,
        guard: &mut CoordinatorState,
        end: ScreenShareEnd,
        request: u64,
        effects: &mut SideEffects,
    ) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        let share = &mut active.screen;
        if request != share.request || share.source.is_none() {
            return;
        }
        if let Some(source) = share.source.take() {
            effects.release_screens.push(source);
        }
        share.transmission = None;
        if end == ScreenShareEnd::Failed {
            active.push_warning(CallWarning::ScreenShareFailed);
        }
        self.publish_active_locked(guard);
    }

    /// The engine says whether the share of `request` is sent now: if that is still the
    /// current share, it shows.
    pub(crate) fn apply_screen_transmission_locked(
        &self,
        guard: &mut CoordinatorState,
        transmission: ScreenTransmission,
        request: u64,
    ) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        let share = &mut active.screen;
        // A report racing a stop or a replacement belongs to the share that went.
        if request != share.request
            || share.source.is_none()
            || share.transmission == Some(transmission)
        {
            return;
        }
        share.transmission = Some(transmission);
        self.publish_active_locked(guard);
    }

    /// The server now announces this peer's share as `announced`: the engine hears of each
    /// change, and counts a share as received only once it is announced.
    pub(crate) fn note_screen_announced_locked(
        guard: &mut CoordinatorState,
        announced: bool,
        effects: &mut SideEffects,
    ) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        if std::mem::replace(&mut active.screen.announced, announced) == announced {
            return;
        }
        Self::enqueue_media_locked(guard, MediaCommand::ScreenAnnounced { announced }, effects);
    }
}
