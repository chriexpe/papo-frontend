//! Whose shares' sound the call receives (Christian, 2026-12-02; `docs/design.md` §17 has no
//! row for it): every share that sends sound, wherever you are and whatever shows, so a share
//! started while Papo is hidden or in another conversation is heard at once. Its picture is
//! received only while it shows (`shell/call_videos.rs`); its sound never follows the picture.
//!
//! The call holds two shares' sound at once (the SDK's bound): the earliest shares come first,
//! so a third waits until one stops or is muted for you, and nobody is cut off by a newer one.
//! A share's sound muted for you (its volume in the person's menu) isn't received at all, which
//! frees its place.
//!
//! Owns the rule and what was last asked of this attempt; asking is the SDK's
//! (`set_screen_audio_interest`), through the fenced control path.

use papo_sdk::{AudioTarget, CallAttemptId, Uuid};
use papo_sdk_ui::ActiveCallView;
use rune::machine::Effects;

use super::{CallState, Control, Effect};

/// The shares heard in one attempt: who shares with sound, in the order they started, and what
/// the SDK was last asked for.
#[derive(Debug, Default)]
pub(super) struct ShareSound {
    attempt: Option<CallAttemptId>,
    /// Everyone sharing with sound, earliest first.
    started: Vec<Uuid>,
    /// What the SDK was last asked to receive in `attempt` (nothing, at its start).
    asked: Vec<Uuid>,
}

impl CallState {
    /// The share-sound interest for `active`, when it changed: those sharing with sound, earliest
    /// first, but those muted for you.
    pub(super) fn share_sound_for(&mut self, active: &ActiveCallView) -> Effects<Effect> {
        let share = &mut self.share_sound;
        if share.attempt != Some(active.attempt) {
            *share = ShareSound {
                attempt: Some(active.attempt),
                ..ShareSound::default()
            };
        }
        let sending: Vec<Uuid> = active
            .participants
            .iter()
            .filter(|participant| participant.user != active.account.user())
            .filter(|participant| participant.device.is_some_and(|device| device.screen_audio))
            .map(|participant| participant.user)
            .collect();
        // A share that stopped leaves the order; a new one goes after those already there.
        share.started.retain(|user| sending.contains(user));
        for user in sending {
            if !share.started.contains(&user) {
                share.started.push(user);
            }
        }
        let wanted: Vec<Uuid> = share
            .started
            .iter()
            .copied()
            .filter(|user| {
                let muted = self.volumes.get(&AudioTarget::screen(*user));
                !muted.is_some_and(|playback| playback.muted)
            })
            .collect();
        let share = &mut self.share_sound;
        if share.asked == wanted {
            return Effects::none();
        }
        share.asked.clone_from(&wanted);
        Effects::one(Effect::Control {
            account: active.account,
            attempt: active.attempt,
            control: Control::ShareSound(wanted),
        })
    }
}
