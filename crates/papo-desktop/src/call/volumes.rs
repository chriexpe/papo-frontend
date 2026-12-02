//! Each person's volumes for you in calls (`docs/design.md` §17.6): their voice's and their
//! share's sound's, apart (Christian, 2026-12-02), the ones [`CallState`] keeps for this run
//! (read from and saved to this device by the shell, `call_volumes`), and the playback controls
//! that bring a call's people to them, as each call starts and as people arrive.
//!
//! Owns the rule only: the call's own view says what it plays, so nothing applied is tracked
//! here; playing it is the SDK's, through the fenced control path.

use std::collections::BTreeMap;

use papo_sdk::{AudioSource, AudioTarget, PlaybackSettings};
use papo_sdk_ui::ActiveCallView;
use rune::machine::Effects;

use super::{CallState, Control, Effect};

impl CallState {
    /// The volume of `target` (a person's voice or their share's sound) for you: full and
    /// unmuted unless set apart.
    pub(crate) fn volume(&self, target: AudioTarget) -> PlaybackSettings {
        self.volumes.get(&target).copied().unwrap_or_default()
    }

    /// Every volume set apart from full and unmuted, to remember.
    pub(crate) fn volumes(&self) -> &BTreeMap<AudioTarget, PlaybackSettings> {
        &self.volumes
    }

    /// Takes the volumes remembered on this device, before any call.
    pub(crate) fn remember_volumes(&mut self, volumes: BTreeMap<AudioTarget, PlaybackSettings>) {
        self.volumes = volumes;
    }

    /// A volume set in a person's menu: kept for this and later calls, and applied to the call
    /// under way if they are in it. A share's sound muted for you is no longer received, and
    /// is received again once unmuted (`share_sound`).
    pub(super) fn volume_set(
        &mut self,
        target: AudioTarget,
        playback: PlaybackSettings,
    ) -> Effects<Effect> {
        if playback == PlaybackSettings::default() {
            self.volumes.remove(&target);
        } else {
            self.volumes.insert(target, playback);
        }
        let Some(active) = self.active().cloned() else {
            return Effects::none();
        };
        let mut effects = self.volumes_for(&active);
        effects.extend(self.share_sound_for(&active));
        effects
    }

    /// The playback controls that bring `active`'s people to the volumes kept for them: one
    /// for each voice or share's sound that plays otherwise (a new call, or someone arriving).
    /// The call's own view says what it plays, so nothing is tracked here.
    pub(super) fn volumes_for(&self, active: &ActiveCallView) -> Effects<Effect> {
        let mut effects = Effects::none();
        for participant in &active.participants {
            if participant.user == active.account.user() {
                continue;
            }
            let sources = [
                (AudioSource::Microphone, participant.playback.microphone),
                (AudioSource::Screen, participant.playback.screen),
            ];
            for (source, playing) in sources {
                let target = AudioTarget {
                    user: participant.user,
                    source,
                };
                let wanted = self.volume(target);
                if playing != wanted {
                    effects.push(Effect::Control {
                        account: active.account,
                        attempt: active.attempt,
                        control: Control::Playback {
                            target,
                            playback: wanted,
                        },
                    });
                }
            }
        }
        effects
    }
}
