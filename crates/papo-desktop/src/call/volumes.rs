//! Each person's volume for you in calls (`docs/design.md` §17.6): the ones [`CallState`]
//! keeps for this run (read from and saved to this device by the shell, `call_volumes`), and
//! the playback controls that bring a call's people to them, as each call starts and as
//! people arrive.
//!
//! Owns the rule only: the call's own view says what it plays, so nothing applied is tracked
//! here; playing it is the SDK's, through the fenced control path.

use std::collections::BTreeMap;

use papo_sdk::{AudioTarget, PlaybackSettings, Uuid};
use papo_sdk_ui::ActiveCallView;
use rune::machine::Effects;

use super::{CallState, Control, Effect};

impl CallState {
    /// `user`'s volume for you: full and unmuted unless set apart.
    pub(crate) fn volume(&self, user: Uuid) -> PlaybackSettings {
        self.volumes.get(&user).copied().unwrap_or_default()
    }

    /// Everyone's volume set apart from full and unmuted, to remember.
    pub(crate) fn volumes(&self) -> &BTreeMap<Uuid, PlaybackSettings> {
        &self.volumes
    }

    /// Takes the volumes remembered on this device, before any call.
    pub(crate) fn remember_volumes(&mut self, volumes: BTreeMap<Uuid, PlaybackSettings>) {
        self.volumes = volumes;
    }

    /// A person's volume set in their menu: kept for this and later calls, and applied to the
    /// call under way if they are in it.
    pub(super) fn volume_set(&mut self, user: Uuid, playback: PlaybackSettings) -> Effects<Effect> {
        if playback == PlaybackSettings::default() {
            self.volumes.remove(&user);
        } else {
            self.volumes.insert(user, playback);
        }
        match self.active() {
            Some(active) => self.volumes_for(active),
            None => Effects::none(),
        }
    }

    /// The playback controls that bring `active`'s people to the volumes kept for them: one
    /// for each whose microphone plays otherwise (a new call, or someone arriving). The call's
    /// own view says what it plays, so nothing is tracked here.
    pub(super) fn volumes_for(&self, active: &ActiveCallView) -> Effects<Effect> {
        let mut effects = Effects::none();
        for participant in &active.participants {
            if participant.user == active.account.user() {
                continue;
            }
            let wanted = self.volume(participant.user);
            if participant.playback.microphone != wanted {
                effects.push(Effect::Control {
                    account: active.account,
                    attempt: active.attempt,
                    control: Control::Playback {
                        target: AudioTarget::microphone(participant.user),
                        playback: wanted,
                    },
                });
            }
        }
        effects
    }
}
