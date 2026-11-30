//! Attempt-fenced control operations backing `CallHandle`.

use crate::Uuid;
use papo_api::gateway::Command;
use std::sync::Arc;

use super::{
    coordinator::{CoordinatorState, SessionCalls, SideEffects},
    fifo::QueuedVoiceCommand,
    local_audio,
    media_port::{MediaCommand, VideoDestination},
    model::{
        AudioProcessing, AudioTarget, CallAttemptId, CallEndReason, CallError, CallPhase,
        CameraFacing, LocalAudio, LocalVolumes, PlaybackSettings, VideoKind, VideoTarget,
    },
};

fn control_attempt(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    runtime: &tokio::runtime::Handle,
    action: impl FnOnce(
        &Arc<SessionCalls>,
        &mut CoordinatorState,
        &mut SideEffects,
    ) -> Result<(), CallError>,
) -> Result<(), CallError> {
    let mut effects = SideEffects::default();
    let result = {
        let mut guard = calls
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !guard
            .active
            .as_ref()
            .is_some_and(|active| active.attempt == attempt && active.phase.is_active())
        {
            return Err(CallError::Ended);
        }
        action(calls, &mut guard, &mut effects)
    };
    calls.execute_effects(effects, runtime);
    result
}

/// Moves the active attempt to `next` microphone-and-sound state, in lock order.
///
/// The server hears about the microphone (`voice_mute`; sound off is local), the media lease
/// about the microphone and the call's sound. The media commands are ordered so the microphone
/// is never live while sound is off. `resend_mic` repeats the microphone even when unchanged,
/// as the microphone control always has.
fn apply_local_audio(
    this: &Arc<SessionCalls>,
    guard: &mut CoordinatorState,
    effects: &mut SideEffects,
    next: LocalAudio,
    resend_mic: bool,
) -> Result<(), CallError> {
    let active = guard.active.as_mut().ok_or(CallError::Ended)?;
    let previous = active.settings.audio;
    active.settings.audio = next;
    let mic_sent = resend_mic || previous.mic_muted() != next.mic_muted();
    let wire =
        (mic_sent && matches!(active.phase, CallPhase::Joined | CallPhase::Connected)).then(|| {
            QueuedVoiceCommand {
                generation: active.generation,
                attempt: active.attempt,
                command: Command::VoiceMute {
                    channel_id: active.channel.to_string(),
                    muted: next.mic_muted(),
                },
                allow_after_end: false,
            }
        });
    if let Some(item) = wire
        && !this.enqueue_wire_locked(guard, item, effects)
    {
        return Err(CallError::Ended);
    }
    for command in
        local_audio::media_commands(previous.mic_muted(), previous.sound_off(), next, resend_mic)
    {
        SessionCalls::enqueue_media_locked(guard, command, effects);
    }
    this.publish_active_locked(guard);
    Ok(())
}

/// Turns the microphone on or off. On while sound is off brings sound back too.
pub(crate) fn set_muted(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    muted: bool,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let current = guard
            .active
            .as_ref()
            .ok_or(CallError::Ended)?
            .settings
            .audio;
        apply_local_audio(this, guard, effects, current.with_mic(!muted), true)
    })
}

/// Turns the call's sound off (with the microphone) or back on (restoring the microphone).
pub(crate) fn set_sound_off(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    off: bool,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let current = guard
            .active
            .as_ref()
            .ok_or(CallError::Ended)?
            .settings
            .audio;
        apply_local_audio(this, guard, effects, current.with_sound(!off), false)
    })
}

/// Tells the media lease that the device choice or the device list changed. Nothing reaches the
/// server and no call state changes here: the engine reports any fallback it makes.
pub(crate) fn devices_changed(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |_this, guard, effects| {
        SessionCalls::enqueue_media_locked(guard, MediaCommand::DevicesChanged, effects);
        Ok(())
    })
}

/// Sets the input and output volume; local only, the server hears nothing.
pub(crate) fn set_volumes(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    change: impl FnOnce(LocalVolumes) -> LocalVolumes,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        let volumes = change(active.settings.volumes);
        if volumes == active.settings.volumes {
            return Ok(());
        }
        active.settings.volumes = volumes;
        SessionCalls::enqueue_media_locked(guard, MediaCommand::SetVolumes { volumes }, effects);
        this.publish_active_locked(guard);
        Ok(())
    })
}

/// Turns echo cancellation or noise suppression on or off; local only, the server hears nothing.
pub(crate) fn set_processing(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    change: impl FnOnce(AudioProcessing) -> AudioProcessing,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        let processing = change(active.settings.processing);
        if processing == active.settings.processing {
            return Ok(());
        }
        active.settings.processing = processing;
        SessionCalls::enqueue_media_locked(
            guard,
            MediaCommand::SetAudioProcessing { processing },
            effects,
        );
        this.publish_active_locked(guard);
        Ok(())
    })
}

/// Updates camera intent, queuing `voice_camera` ahead of any renegotiation offer.
pub(crate) fn set_camera(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    on: bool,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        active.settings.camera_on = on;
        let wire = matches!(active.phase, CallPhase::Joined | CallPhase::Connected).then(|| {
            QueuedVoiceCommand {
                generation: active.generation,
                attempt: active.attempt,
                command: Command::VoiceCamera {
                    channel_id: active.channel.to_string(),
                    on,
                },
                allow_after_end: false,
            }
        });
        if let Some(item) = wire
            && !this.enqueue_wire_locked(guard, item, effects)
        {
            return Err(CallError::Ended);
        }
        SessionCalls::enqueue_media_locked(guard, MediaCommand::SetCamera { on }, effects);
        this.publish_active_locked(guard);
        Ok(())
    })
}

/// Updates desired camera facing direction.
pub(crate) fn set_camera_facing(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    facing: CameraFacing,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        active.settings.camera_facing = facing;
        SessionCalls::enqueue_media_locked(
            guard,
            MediaCommand::SetCameraFacing { facing },
            effects,
        );
        this.publish_active_locked(guard);
        Ok(())
    })
}

/// Sets independent receiver gain (`0..=200`) and mute for one audio track identity, without
/// changing speaking state or the other source's settings.
pub(crate) fn set_playback(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    target: AudioTarget,
    gain_percent: u16,
    muted: bool,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        let playback = PlaybackSettings::new(gain_percent, muted);
        active.playback.insert(target, playback);
        SessionCalls::enqueue_media_locked(
            guard,
            MediaCommand::SetPlayback { target, playback },
            effects,
        );
        this.publish_active_locked(guard);
        Ok(())
    })
}

/// Updates ordered UI video interest and reconciles `track_subscribe` / `track_unsubscribe`.
pub(crate) fn set_video_interest(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    targets: Vec<VideoTarget>,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        let changed = active.subscriptions.set_interest(targets);
        if changed {
            let (revision, slots) = active.next_slot_plan(&guard.reducer);
            SessionCalls::enqueue_media_locked(
                guard,
                MediaCommand::SetVideoSlotPlan { revision, slots },
                effects,
            );
            this.publish_active_locked(guard);
        }
        this.reconcile_subscriptions_locked(guard, effects);
        Ok(())
    })
}

/// Binds a host video destination to `(participant, kind)` and updates the active video slot plan.
pub(crate) fn bind_video(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    participant: Uuid,
    kind: VideoKind,
    destination: Arc<dyn VideoDestination>,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        let key = (participant, kind);
        if let Some(old) = active.destinations.get(&key)
            && !Arc::ptr_eq(old, &destination)
        {
            effects.revoke_destinations.push(Arc::clone(old));
        }
        active.destinations.insert(key, destination);
        let (revision, slots) = active.next_slot_plan(&guard.reducer);
        SessionCalls::enqueue_media_locked(
            guard,
            MediaCommand::SetVideoSlotPlan { revision, slots },
            effects,
        );
        this.publish_active_locked(guard);
        Ok(())
    })
}

/// Unbinds and revokes any host video destination for `(participant, kind)`.
pub(crate) fn unbind_video(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    participant: Uuid,
    kind: VideoKind,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        if let Some(old) = active.destinations.remove(&(participant, kind)) {
            effects.revoke_destinations.push(old);
        }
        let (revision, slots) = active.next_slot_plan(&guard.reducer);
        SessionCalls::enqueue_media_locked(
            guard,
            MediaCommand::SetVideoSlotPlan { revision, slots },
            effects,
        );
        this.publish_active_locked(guard);
        Ok(())
    })
}

/// Records host audio focus loss: mutes the active call attempt; stale attempts are ignored.
pub(crate) fn on_audio_focus_lost(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        active.host_audio_focus = false;
        let current = active.settings.audio;
        apply_local_audio(this, guard, effects, current.with_mic(false), false)
    })
}

/// Records host audio focus regain without ever unmuting the microphone.
pub(crate) fn on_audio_focus_regained(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, _effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        active.host_audio_focus = true;
        this.publish_active_locked(guard);
        Ok(())
    })
}

/// Ends this specific attempt if it is still current; returns `true` iff it ended that attempt.
pub(crate) fn leave_attempt(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    reason: CallEndReason,
    runtime: &tokio::runtime::Handle,
) -> bool {
    let mut effects = SideEffects::default();
    let ended = {
        let mut guard = calls
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard
            .active
            .as_ref()
            .is_some_and(|active| active.attempt == attempt && active.phase.is_active())
        {
            calls.finish_active_locked(&mut guard, reason, true, &mut effects);
            true
        } else {
            false
        }
    };
    calls.execute_effects(effects, runtime);
    ended
}
