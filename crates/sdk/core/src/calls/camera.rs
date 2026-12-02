//! The call's local camera: whether it is published (`voice_camera` and the media lease) and
//! whether the server announces it, which way it faces, the local preview that shows it to the
//! person, and what a camera failure does to all three. The device and its capture are the media
//! engine's; the attempt and its fences are the coordinator's.
//!
//! A camera that fails is turned off for good: the intent goes off and the server is told, so
//! nobody waits on a picture that will not come. The engine names the request that failed, so a
//! failure that arrives after the person asked again never turns the newer request off.

use std::sync::Arc;

use papo_api::gateway::Command;

use super::{
    attempt::ActiveAttempt,
    controls::control_attempt,
    coordinator::{CoordinatorState, SessionCalls, SideEffects},
    fifo::QueuedVoiceCommand,
    handle::CallHandle,
    media_port::{CameraFailure, MediaCommand, VideoDestination},
    model::{CallError, CallPhase, CallWarning, CameraFacing},
};

impl CallHandle {
    /// Sets local camera publication intent (`voice_camera` is ordered ahead of the offer).
    ///
    /// The camera starts off. If it can't be opened or stops, it is turned off again (the
    /// intent, the server's flag and the engine together) with `CallWarning::CameraUnavailable`
    /// or `CallWarning::CameraBusy`; audio goes on. Turning it on again is a new request.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_camera(&self, on: bool) -> Result<(), CallError> {
        control_attempt(
            &self.calls,
            self.attempt,
            &self.runtime,
            |this, guard, effects| {
                let active = guard.active.as_mut().ok_or(CallError::Ended)?;
                active.settings.camera_on = on;
                if !on {
                    active.camera_transmission = None;
                }
                active.camera_request = active.camera_request.saturating_add(1);
                let request = active.camera_request;
                if on {
                    clear_camera_warnings(active);
                }
                if let Some(item) = voice_camera(active, on)
                    && !this.enqueue_wire_locked(guard, item, effects)
                {
                    return Err(CallError::Ended);
                }
                SessionCalls::enqueue_media_locked(
                    guard,
                    MediaCommand::SetCamera { on, request },
                    effects,
                );
                this.publish_active_locked(guard);
                Ok(())
            },
        )
    }

    /// Sets local camera facing direction.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn set_camera_facing(&self, facing: CameraFacing) -> Result<(), CallError> {
        control_attempt(
            &self.calls,
            self.attempt,
            &self.runtime,
            |this, guard, effects| {
                let active = guard.active.as_mut().ok_or(CallError::Ended)?;
                active.settings.camera_facing = facing;
                SessionCalls::enqueue_media_locked(
                    guard,
                    MediaCommand::SetCameraFacing { facing },
                    effects,
                );
                this.publish_active_locked(guard);
                Ok(())
            },
        )
    }

    /// Shows the camera to the person in `destination`: the picture the call sends, from the
    /// same capture, never echoed back by the server. A bound preview keeps the camera open
    /// whether or not it is published, so bind one only while it is on screen; its frames are
    /// as captured (mirroring is the presenter's). Binding another destination replaces and
    /// revokes this one; the call's end revokes it. A revoked destination never takes frames
    /// again: bind a new one.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn bind_local_preview(
        &self,
        destination: Arc<dyn VideoDestination>,
    ) -> Result<(), CallError> {
        set_local_preview(self, Some(destination))
    }

    /// Stops the local preview and revokes its destination. If the camera isn't published
    /// either, it closes.
    ///
    /// # Errors
    /// Returns `CallError::Ended` if this attempt has already ended.
    pub fn unbind_local_preview(&self) -> Result<(), CallError> {
        set_local_preview(self, None)
    }
}

fn set_local_preview(
    handle: &CallHandle,
    destination: Option<Arc<dyn VideoDestination>>,
) -> Result<(), CallError> {
    control_attempt(
        &handle.calls,
        handle.attempt,
        &handle.runtime,
        |this, guard, effects| {
            let active = guard.active.as_mut().ok_or(CallError::Ended)?;
            let unchanged = match (&active.local_preview, &destination) {
                (Some(bound), Some(next)) => Arc::ptr_eq(bound, next),
                (None, None) => true,
                _ => false,
            };
            if unchanged {
                return Ok(());
            }
            if let Some(previous) =
                std::mem::replace(&mut active.local_preview, destination.clone())
            {
                effects.revoke_destinations.push(previous);
            }
            if destination.is_some() {
                clear_camera_warnings(active);
            }
            SessionCalls::enqueue_media_locked(
                guard,
                MediaCommand::SetLocalPreview { destination },
                effects,
            );
            this.publish_active_locked(guard);
            Ok(())
        },
    )
}

impl SessionCalls {
    /// The engine reports the camera failed under `request`: warn, and if that is still the
    /// person's latest request, turn the camera off here and on the server, as the engine did.
    pub(crate) fn apply_camera_failed_locked(
        &self,
        guard: &mut CoordinatorState,
        failure: CameraFailure,
        request: u64,
        effects: &mut SideEffects,
    ) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        clear_camera_warnings(active);
        active.push_warning(match failure {
            CameraFailure::Unavailable => CallWarning::CameraUnavailable,
            CameraFailure::Busy => CallWarning::CameraBusy,
        });
        let latest = request == active.camera_request;
        if latest && active.settings.camera_on {
            active.settings.camera_on = false;
            active.camera_transmission = None;
            if let Some(item) = voice_camera(active, false) {
                // An ended attempt sends nothing anyway; the state above is what is published.
                let _ = self.enqueue_wire_locked(guard, item, effects);
            }
        }
        self.publish_active_locked(guard);
    }
}

impl SessionCalls {
    /// The server now announces this peer's camera as `announced`: the engine hears of each
    /// change, and counts a publication it made as received only once it is announced.
    pub(crate) fn note_camera_announced_locked(
        guard: &mut CoordinatorState,
        announced: bool,
        effects: &mut SideEffects,
    ) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        if std::mem::replace(&mut active.camera_announced, announced) == announced {
            return;
        }
        Self::enqueue_media_locked(guard, MediaCommand::CameraAnnounced { announced }, effects);
    }
}

/// Clears what an earlier camera failure said, so the next one is said again.
pub(crate) fn clear_camera_warnings(active: &mut ActiveAttempt) {
    active.clear_warning(CallWarning::CameraUnavailable);
    active.clear_warning(CallWarning::CameraBusy);
}

/// `voice_camera` for `active`, once the server has admitted it (before that, `voice_joined`
/// sends the intent).
fn voice_camera(active: &ActiveAttempt, on: bool) -> Option<QueuedVoiceCommand> {
    matches!(active.phase, CallPhase::Joined | CallPhase::Connected).then(|| QueuedVoiceCommand {
        generation: active.generation,
        attempt: active.attempt,
        command: Command::VoiceCamera {
            channel_id: active.channel.to_string(),
            on,
        },
        allow_after_end: false,
    })
}
