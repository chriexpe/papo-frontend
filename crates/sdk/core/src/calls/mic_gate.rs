//! How an attempt's input mode and push to talk become the engine's gate ([`MicGate`]), and
//! the controls that move them: press, release and cancel from a client's inputs, the input
//! settings, and the end of a release delay on the SDK's clock.
//!
//! The gate never touches the device; turning the microphone off closes the gate too, at once,
//! in every mode, ahead of the device closing. The microphone turned off (or the sound) ends
//! every hold first, so a press can't reopen a microphone the person closed, and a hold never
//! outlives the device it was made on: a capture that stops or fails, a fallback, or the
//! host's device change ends it too. A press while the microphone is off, or in voice activity,
//! is ignored, not remembered. The attempt owns its push to talk, so a new call never inherits
//! a hold; a release delay's timer is fenced by attempt and epoch, and dies with the attempt.
//!
//! The engine hears the gate only when it changes ([`MediaCommand::SetMicGate`]); the attempt's
//! [`MicTransmission`] is what clients show. Key repeats change nothing and publish nothing.

use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

use super::{
    attempt::ActiveAttempt,
    controls::control_attempt,
    coordinator::{CoordinatorState, SessionCalls, SideEffects},
    input::{InputMode, InputSettings, MicGate, MicTransmission},
    media_port::{CaptureState, MediaCommand},
    model::{CallAttemptId, CallError},
    push_to_talk::{PushToTalkSource, ReleaseDue},
};

/// The gate `active`'s settings and holds give. A microphone turned off closes it in every
/// mode: the device closes too, but behind the engine's other commands, and the gate at once.
pub(crate) fn gate_of(active: &ActiveAttempt) -> MicGate {
    let input = active.settings.input;
    let open = !active.settings.audio.mic_muted()
        && match input.mode {
            InputMode::PushToTalk => active.push_to_talk.open(),
            _ => true,
        };
    MicGate {
        open,
        threshold_dbov: input.threshold_dbov(),
    }
}

/// Whether `active` sends its microphone now, as clients show it.
pub(crate) fn transmission_of(active: &ActiveAttempt) -> MicTransmission {
    if active.settings.audio.mic_muted() || active.mic_capture != CaptureState::Active {
        MicTransmission::Off
    } else if active.settings.input.mode == InputMode::PushToTalk && !active.push_to_talk.open() {
        MicTransmission::Waiting
    } else {
        MicTransmission::Sending
    }
}

/// The engine says the microphone's capture is now `state`. A capture that stopped or failed
/// takes its holds with it; one that opens keeps a hold made while it was opening (a press
/// while joining or right after turning the microphone on).
pub(crate) fn capture_reported_locked(
    guard: &mut CoordinatorState,
    state: CaptureState,
    effects: &mut SideEffects,
) {
    if let Some(active) = guard.active.as_mut() {
        if active.mic_capture == CaptureState::Active && state != CaptureState::Active {
            active.push_to_talk.cancel_all();
        }
        active.mic_capture = state;
    }
    sync_locked(guard, effects);
}

/// Another microphone took over (a fallback, or the chosen one came back): holds made on the
/// one before end.
pub(crate) fn microphone_replaced_locked(guard: &mut CoordinatorState, effects: &mut SideEffects) {
    if let Some(active) = guard.active.as_mut() {
        active.push_to_talk.cancel_all();
    }
    sync_locked(guard, effects);
}

/// Tells the engine the gate if it changed since it was last told. Before the lease exists the
/// change waits: the lease starts from the attempt's gate (`startup.rs`).
pub(crate) fn sync_locked(guard: &mut CoordinatorState, effects: &mut SideEffects) {
    let Some(active) = guard.active.as_mut() else {
        return;
    };
    let gate = gate_of(active);
    if gate == active.mic_gate {
        return;
    }
    active.mic_gate = gate;
    SessionCalls::enqueue_media_locked(guard, MediaCommand::SetMicGate(gate), effects);
}

/// What the person sees of the attempt's microphone, to tell whether a change shows.
fn seen(active: &ActiveAttempt) -> (MicGate, MicTransmission) {
    (gate_of(active), transmission_of(active))
}

/// Applies `change` to the active attempt's push to talk, then tells the engine and publishes
/// only if the gate or what clients show moved.
fn change_holds(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    runtime: &tokio::runtime::Handle,
    change: impl FnOnce(&mut ActiveAttempt) -> Option<ReleaseDue>,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        let before = seen(active);
        if let Some(due) = change(active) {
            effects.push_to_talk_release = Some((active.attempt, due, active.cancel.clone()));
        }
        let changed = seen(active) != before;
        sync_locked(guard, effects);
        if changed {
            this.publish_active_locked(guard);
        }
        Ok(())
    })
}

/// `source` went down: the microphone is sent while it holds. Ignored while the microphone is
/// off or the input mode is voice activity: a press never turns a microphone on.
pub(crate) fn press(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    source: PushToTalkSource,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    change_holds(calls, attempt, runtime, |active| {
        let armed = active.settings.input.mode == InputMode::PushToTalk
            && !active.settings.audio.mic_muted();
        if armed {
            active.push_to_talk.press(source);
        }
        None
    })
}

/// `source` let go: sending stops after the release delay, unless another source still holds
/// or it is pressed again first.
pub(crate) fn release(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    source: PushToTalkSource,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    change_holds(calls, attempt, runtime, |active| {
        let delay = Duration::from_millis(u64::from(active.settings.input.release_delay_ms));
        active
            .push_to_talk
            .release(source, tokio::time::Instant::now(), delay)
    })
}

/// `source` can't say when it lets go anymore (its key changed, its window lost the focus, its
/// registration ended): its hold ends now, without the release delay.
pub(crate) fn cancel(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    source: PushToTalkSource,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    change_holds(calls, attempt, runtime, |active| {
        active.push_to_talk.cancel(source);
        None
    })
}

/// Sets the input mode and its settings, clamped. A new mode ends every hold.
pub(crate) fn set_input(
    calls: &Arc<SessionCalls>,
    attempt: CallAttemptId,
    input: InputSettings,
    runtime: &tokio::runtime::Handle,
) -> Result<(), CallError> {
    control_attempt(calls, attempt, runtime, |this, guard, effects| {
        let active = guard.active.as_mut().ok_or(CallError::Ended)?;
        let input = input.clamped();
        if input == active.settings.input {
            return Ok(());
        }
        if input.mode != active.settings.input.mode {
            active.push_to_talk.cancel_all();
        }
        active.settings.input = input;
        sync_locked(guard, effects);
        this.publish_active_locked(guard);
        Ok(())
    })
}

/// Waits for a release delay to end, then closes the gate if nothing replaced it.
pub(crate) fn spawn_release(
    calls: Arc<SessionCalls>,
    attempt: CallAttemptId,
    due: ReleaseDue,
    cancel: CancellationToken,
    runtime: &tokio::runtime::Handle,
) {
    let rt_handle = runtime.clone();
    runtime.spawn(async move {
        tokio::select! {
            biased;
            () = cancel.cancelled() => return,
            () = tokio::time::sleep_until(due.at) => {}
        }
        let mut effects = SideEffects::default();
        {
            let mut guard = calls
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let closed = guard.active.as_mut().is_some_and(|active| {
                active.attempt == attempt
                    && active.phase.is_active()
                    && active.push_to_talk.release_due(due.epoch)
            });
            if closed {
                sync_locked(&mut guard, &mut effects);
                calls.publish_active_locked(&mut guard);
            }
        }
        calls.execute_effects(effects, &rt_handle);
    });
}
