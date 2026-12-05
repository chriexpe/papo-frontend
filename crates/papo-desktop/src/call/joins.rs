//! How a Join moves (`docs/design.md` §17.2, §17.3): Join on a stage, Try again and Rejoin on
//! the call pill, the SDK's answer, Leave on a stage or the pill, and an ending put away.
//!
//! Owns the rules of [`CallState`]'s Join on its way and of the ending it shows: one Join at a
//! time (a Join elsewhere replaces it), Leave tied to the call it was pressed for, and an
//! ending dismissed by its own attempt, never by clearing the SDK's retained one.

use papo_sdk::{AccountId, CallAttemptId, CallError, CallSettings, LocalAudio, Uuid};
use papo_sdk_ui::{ClientCall, VoiceCapability};
use rune::machine::Effects;

use super::ending::Ending;
use super::{CallState, Control, Effect, Joining, Refused};

impl CallState {
    /// Join pressed on `channel`'s stage, seen from `account`, with the stage's microphone.
    pub(super) fn join_pressed(&mut self, account: AccountId, channel: Uuid) -> Effects<Effect> {
        let (mic_on, camera_on) = (self.join_mic, self.join_camera);
        self.join(account, channel, mic_on, camera_on)
    }

    /// Joins `channel` on `account` with the microphone and camera on or off.
    fn join(
        &mut self,
        account: AccountId,
        channel: Uuid,
        mic_on: bool,
        camera_on: bool,
    ) -> Effects<Effect> {
        let already_in = self
            .active()
            .is_some_and(|active| active.account == account && active.channel == channel);
        let joining_here = self
            .joining
            .is_some_and(|joining| joining.account == account && joining.channel == channel);
        // No second Join into the same call, and none into the call you are in.
        if joining_here || already_in {
            return Effects::none();
        }
        // A Join elsewhere replaces the one on its way.
        let mut effects = self.give_up_join();
        self.joins += 1;
        self.joining = Some(Joining {
            join: self.joins,
            account,
            channel,
            attempt: None,
        });
        self.refused = None;
        let audio = if mic_on {
            LocalAudio::Live
        } else {
            LocalAudio::MicOff
        };
        effects.push(Effect::Join {
            join: self.joins,
            account,
            channel,
            settings: CallSettings {
                audio,
                // Off unless turned on beside Join (§17.2).
                camera_on,
                volumes: self.voice.volumes,
                processing: self.voice.processing,
                input: self.voice.input,
                ..CallSettings::default()
            },
        });
        effects
    }

    /// Try again or Rejoin on the pill of the ending of `account`'s `attempt`: the same call,
    /// joined with the microphone as that attempt last had it. Only while that ending shows and
    /// joining there is allowed, as Join would be.
    pub(super) fn retry_pressed(
        &mut self,
        account: AccountId,
        attempt: CallAttemptId,
    ) -> Effects<Effect> {
        let Some(ending) = self.shown_ending().filter(|ending| {
            ending.account == account
                && ending.attempt == attempt
                && Ending::of(ending.reason).and_then(Ending::retry).is_some()
        }) else {
            return Effects::none();
        };
        let channel = ending.channel;
        if self.access(account, channel) != VoiceCapability::Allowed {
            return Effects::none();
        }
        // The ending stays until the new attempt replaces it: a Join refused before any call
        // starts leaves it, and its retry, where it was.
        let mic_on = match self.last_audio {
            Some((last, audio)) if last == attempt => !audio.mic_muted(),
            _ => self.join_mic_default,
        };
        // The camera starts off on every join, a Rejoin included (§17.2).
        self.join(account, channel, mic_on, false)
    }

    /// The pill's ✕ on the ending of `account`'s `attempt`.
    pub(super) fn ending_dismissed(&mut self, account: AccountId, attempt: CallAttemptId) {
        if self
            .shown_ending()
            .is_some_and(|ending| ending.account == account && ending.attempt == attempt)
        {
            self.dismissed = Some((account, attempt));
        }
    }

    /// The window moved on from the conversation it showed: from call channel `from`'s stage,
    /// if it was one. "You left" goes (§17.3), and so does an ending that stage was showing:
    /// it was seen there.
    pub(super) fn moved_on(&mut self, from: Option<(AccountId, Uuid)>) {
        let Some(ending) = self.shown_ending() else {
            return;
        };
        let left = Ending::of(ending.reason) == Some(Ending::Left);
        let seen = from == Some((ending.account, ending.channel));
        if left || seen {
            self.dismissed = Some((ending.account, ending.attempt));
        }
    }

    pub(super) fn join_answered(&mut self, join: u64, result: Result<CallAttemptId, CallError>) {
        let Some(joining) = self.joining.as_mut().filter(|joining| joining.join == join) else {
            return;
        };
        match result {
            Ok(attempt) => {
                let shown = match &self.client {
                    Some(ClientCall::Active(active)) => active.attempt == attempt,
                    Some(ClientCall::Ended(ending)) => ending.attempt == attempt,
                    Some(_) | None => false,
                };
                if shown {
                    self.joining = None;
                } else {
                    joining.attempt = Some(attempt);
                }
            }
            Err(error) => {
                self.refused = Some(Refused {
                    account: joining.account,
                    channel: joining.channel,
                    error,
                });
                self.joining = None;
            }
        }
    }

    /// Leave on `channel`'s stage or on its call's pill: on a joining stage, its Join is given
    /// up (and the call it started, if the SDK already answered); for the call you are in, that
    /// call is left and any Join on its way given up with it.
    pub(super) fn leave_pressed(&mut self, account: AccountId, channel: Uuid) -> Effects<Effect> {
        let in_it = self
            .active()
            .filter(|active| active.account == account && active.channel == channel)
            .map(|active| (active.account, active.attempt));
        let joining_here = self
            .joining
            .is_some_and(|joining| joining.account == account && joining.channel == channel);
        if !joining_here && in_it.is_none() {
            return Effects::none();
        }
        let mut effects = self.give_up_join();
        if let Some((account, attempt)) = in_it {
            effects.push(Effect::Control {
                account,
                attempt,
                control: Control::Leave,
            });
        }
        effects
    }

    /// Gives up the Join on its way, if any: the control task drops it, or leaves the call it
    /// started if the switch already finished; an attempt answered here is left too.
    fn give_up_join(&mut self) -> Effects<Effect> {
        let mut effects = Effects::none();
        let Some(joining) = self.joining.take() else {
            return effects;
        };
        effects.push(Effect::CancelJoin { join: joining.join });
        if let Some(attempt) = joining.attempt {
            effects.push(Effect::Control {
                account: joining.account,
                attempt,
                control: Control::Leave,
            });
        }
        effects
    }
}
