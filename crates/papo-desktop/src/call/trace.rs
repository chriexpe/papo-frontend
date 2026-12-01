//! What the log says about the client's call as the desktop sees it: each attempt's phase,
//! transport and microphone capture as they change, its warnings, how it ended, and when it
//! stops being shown with no ending (a switch draining). Only kinds and numbers: no names,
//! addresses or content.
//!
//! Owns nothing but the wording; the call and its ending are the SDK's.

use papo_sdk_ui::{ActiveCallView, ClientCall};

/// Logs what changed from `before` to `after`.
pub(crate) fn changed(before: Option<&ClientCall>, after: Option<&ClientCall>) {
    match (before, after) {
        (Some(ClientCall::Active(old)), Some(ClientCall::Active(new)))
            if old.attempt == new.attempt =>
        {
            progressed(Some(old), new);
        }
        (_, Some(ClientCall::Active(new))) => progressed(None, new),
        (_, Some(ClientCall::Ended(ending))) if before != after => log::info!(
            "call attempt {:?} ended: {:?}",
            ending.attempt,
            ending.reason
        ),
        (Some(ClientCall::Active(old)), None) => log::info!(
            "call attempt {:?} no longer shown, with no ending (a switch draining it)",
            old.attempt
        ),
        _ => {}
    }
}

/// Logs an attempt's changes since `old` (all of it for a new attempt).
fn progressed(old: Option<&ActiveCallView>, new: &ActiveCallView) {
    // Most posts change none of this (a round trip, a speaker): nothing to format then.
    if old.is_some_and(|old| {
        old.phase == new.phase
            && old.transport == new.transport
            && old.mic_capture == new.mic_capture
            && old.settings.audio == new.settings.audio
            && old.warnings == new.warnings
    }) {
        return;
    }
    let was = |read: fn(&ActiveCallView) -> String| old.map(read);
    let now = |read: fn(&ActiveCallView) -> String| read(new);
    for read in [
        (|view: &ActiveCallView| format!("phase {:?}", view.phase))
            as fn(&ActiveCallView) -> String,
        |view| format!("transport {:?}", view.transport),
        |view| format!("microphone capture {:?}", view.mic_capture),
        |view| format!("audio {:?}", view.settings.audio),
        |view| format!("warnings {:?}", view.warnings),
    ] {
        if was(read).as_deref() != Some(now(read).as_str()) {
            log::info!("call attempt {:?}: {}", new.attempt, now(read));
        }
    }
}
