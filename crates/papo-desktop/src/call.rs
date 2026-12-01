//! The desktop's side of the client's one call (`docs/design.md` §17): what the shell keeps of
//! it, and how presses on the stage move it.
//!
//! Owns presentation only: the last views the SDK posted (the client's call from
//! `ClientCallService`, each signed-in account's rooms and voice access from `CallService`),
//! who talks over time (the SDK's `Talkers`, fed here with the moment each view was seen), how
//! the next Join arrives, a Join on its way and one the SDK refused. The call itself (its
//! phases, its microphone and sound, how it ended) stays the SDK's: a press becomes an
//! [`Effect`] the shell hands to `control`, which runs it on the SDK runtime fenced to the
//! account and attempt the press saw. What a stage or a row draws from this is `shown`'s; the
//! watches that post the views are `watch`'s.
//!
//! Visiting a call channel is not joining it: nothing here joins except [`Event::JoinPressed`].

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;

use papo_sdk::{AccountId, CallAttemptId, CallError, CallSettings, LocalAudio, Uuid};
use papo_sdk_ui::{ActiveCallView, CallView, ClientCall, Talkers};
use rune::machine::Effects;

pub(crate) mod control;
mod ending;
#[cfg(test)]
pub(crate) mod fixtures;
pub(crate) mod shown;
#[cfg(test)]
mod tests;
pub(crate) mod trace;
pub(crate) mod watch;

pub(crate) use ending::Setback;

/// What the shell keeps of the client's call and of the rooms it can see.
pub(crate) struct CallState {
    /// The client's call as `ClientCallService` last posted it.
    client: Option<ClientCall>,
    /// Each signed-in account's rooms and voice access, as its `CallService` last posted them.
    accounts: HashMap<AccountId, Arc<CallView>>,
    /// Who talks in the client's call, over time.
    talkers: Talkers,
    /// Who talks in each room watched without joining it, by account and channel.
    room_talkers: HashMap<(AccountId, Uuid), Talkers>,
    /// When the views were last taken in, or the talkers last looked at: what rings read.
    now: Instant,
    /// Whether the next Join arrives with the microphone on (the stage's mic button).
    join_mic: bool,
    /// What `join_mic` goes back to after each Join: the desktop's default (§17.2), not the
    /// SDK's safe one, which is off.
    join_mic_default: bool,
    /// A Join on its way, until the client's call shows it or it fails.
    joining: Option<Joining>,
    /// A Join the SDK refused before any call started, until the next.
    refused: Option<Refused>,
    /// The newest attempt seen: joining pauses media once per attempt.
    seen_attempt: Option<CallAttemptId>,
    /// Numbers Joins: only the newest one's answer counts.
    joins: u64,
}

/// A Join on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Joining {
    join: u64,
    account: AccountId,
    channel: Uuid,
    /// The attempt it started, once the SDK answered.
    attempt: Option<CallAttemptId>,
}

/// A Join the SDK refused before any call started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Refused {
    account: AccountId,
    channel: Uuid,
    error: CallError,
}

/// What happened, for [`CallState::step`].
#[derive(Debug)]
pub(crate) enum Event {
    /// The client's call now.
    ClientPosted(Option<ClientCall>),
    /// An account's rooms and voice access now; `None` once its session closed.
    AccountPosted(AccountId, Option<CallView>),
    /// Join was pressed on `channel`'s stage, shown for `account`.
    JoinPressed { account: AccountId, channel: Uuid },
    /// The SDK answered Join number `join`: the attempt it started, or why none did.
    JoinAnswered {
        join: u64,
        result: Result<CallAttemptId, CallError>,
    },
    /// The stage's microphone before Join: how the call will be joined.
    JoinMicPressed,
    /// The call's microphone control.
    MicPressed,
    /// The call's sound control.
    SoundPressed,
    /// Leave, on `channel`'s stage seen from `account`: the Join on its way there, or the call
    /// there.
    LeavePressed { account: AccountId, channel: Uuid },
    /// Time passed: a ring's hold may have run out.
    Tick,
}

/// What the shell does for an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Join `channel` on `account`, moving the client's call there (`switch_call`).
    Join {
        join: u64,
        account: AccountId,
        channel: Uuid,
        settings: CallSettings,
    },
    /// Give up Join number `join`; a call it already started is left.
    CancelJoin { join: u64 },
    /// A control for the call `account` and `attempt` were on screen for.
    Control {
        account: AccountId,
        attempt: CallAttemptId,
        control: Control,
    },
    /// A call started: media sound pauses (§17.5).
    QuietMedia,
}

/// A control on a call under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    /// Turn the microphone off (`true`) or on.
    Mute(bool),
    /// Turn the call's sound off (`true`) or on.
    SoundOff(bool),
    /// Leave the call.
    Leave,
}

impl CallState {
    /// Nothing posted yet; a Join arrives with the microphone on unless
    /// `join_mic_default` says off.
    pub(crate) fn new(join_mic_default: bool, now: Instant) -> CallState {
        CallState {
            client: None,
            accounts: HashMap::new(),
            talkers: Talkers::new(),
            room_talkers: HashMap::new(),
            now,
            join_mic: join_mic_default,
            join_mic_default,
            joining: None,
            refused: None,
            seen_attempt: None,
            joins: 0,
        }
    }

    /// Takes `event`, seen at `now`, and returns what the shell must do for it.
    pub(crate) fn step(&mut self, event: Event, now: Instant) -> Effects<Effect> {
        self.now = now;
        match event {
            Event::ClientPosted(client) => self.client_posted(client),
            Event::AccountPosted(account, view) => {
                self.account_posted(account, view);
                Effects::none()
            }
            Event::JoinPressed { account, channel } => self.join_pressed(account, channel),
            Event::JoinAnswered { join, result } => {
                self.join_answered(join, result);
                Effects::none()
            }
            Event::JoinMicPressed => {
                self.join_mic = !self.join_mic;
                Effects::none()
            }
            Event::MicPressed => self.control(|audio| Control::Mute(!audio.mic_muted())),
            Event::SoundPressed => self.control(|audio| Control::SoundOff(!audio.sound_off())),
            Event::LeavePressed { account, channel } => self.leave_pressed(account, channel),
            Event::Tick => Effects::none(),
        }
    }

    /// The client's call as last posted.
    pub(crate) fn client(&self) -> Option<&ClientCall> {
        self.client.as_ref()
    }

    /// The call under way, if any.
    pub(crate) fn active(&self) -> Option<&ActiveCallView> {
        match &self.client {
            Some(ClientCall::Active(active)) => Some(active),
            _ => None,
        }
    }

    /// `account`'s rooms and voice access, once posted.
    pub(crate) fn account(&self, account: AccountId) -> Option<&CallView> {
        self.accounts.get(&account).map(Arc::as_ref)
    }

    /// Whether the next Join arrives with the microphone on.
    #[cfg(test)]
    pub(crate) fn join_mic(&self) -> bool {
        self.join_mic
    }

    /// When a ring on screen next goes with no new view, if one will: in the call, or in a room
    /// of `shown` (the account whose channels the list shows). Rooms elsewhere wait for their
    /// next view, and nothing on screen reads recency yet.
    pub(crate) fn next_change(&self, shown: Option<AccountId>) -> Option<Instant> {
        let call = self
            .active()
            .is_some()
            .then(|| self.talkers.next_ring_change(self.now))
            .flatten();
        self.room_talkers
            .iter()
            .filter(|((owner, _), _)| Some(*owner) == shown)
            .filter_map(|(_, talkers)| talkers.next_ring_change(self.now))
            .chain(call)
            .min()
    }

    fn client_posted(&mut self, client: Option<ClientCall>) -> Effects<Effect> {
        let mut effects = Effects::none();
        match &client {
            Some(ClientCall::Active(active)) => {
                self.talkers.observe(active, self.now);
                if self.seen_attempt != Some(active.attempt) {
                    self.seen_attempt = Some(active.attempt);
                    self.refused = None;
                    effects.push(Effect::QuietMedia);
                }
                let shows_join = self.joining.is_some_and(|joining| {
                    joining.attempt == Some(active.attempt)
                        || (joining.account == active.account && joining.channel == active.channel)
                });
                if shows_join {
                    self.joining = None;
                    // Joined as chosen: the next Join starts from the default again.
                    self.join_mic = self.join_mic_default;
                }
            }
            Some(ClientCall::Ended(ending)) => {
                if self
                    .joining
                    .is_some_and(|joining| joining.attempt == Some(ending.attempt))
                {
                    self.joining = None;
                }
            }
            // The client's call shows nothing while a switch drains the previous one.
            Some(_) | None => {}
        }
        self.client = client;
        effects
    }

    fn account_posted(&mut self, account: AccountId, view: Option<CallView>) {
        let Some(view) = view else {
            self.accounts.remove(&account);
            self.room_talkers.retain(|(owner, _), _| *owner != account);
            return;
        };
        let rooms: &BTreeMap<Uuid, _> = &view.rooms;
        self.room_talkers
            .retain(|(owner, channel), _| *owner != account || rooms.contains_key(channel));
        for room in rooms.values() {
            self.room_talkers
                .entry((account, room.channel))
                .or_default()
                .observe_room(room, self.now);
        }
        self.accounts.insert(account, Arc::new(view));
    }

    fn join_pressed(&mut self, account: AccountId, channel: Uuid) -> Effects<Effect> {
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
        let audio = if self.join_mic {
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
                // The camera always starts off (§17.2).
                camera_on: false,
                ..CallSettings::default()
            },
        });
        effects
    }

    fn join_answered(&mut self, join: u64, result: Result<CallAttemptId, CallError>) {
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

    /// A control for the call on screen, from its local audio now.
    fn control(&self, control: impl FnOnce(LocalAudio) -> Control) -> Effects<Effect> {
        let Some(active) = self.active() else {
            return Effects::none();
        };
        Effects::one(Effect::Control {
            account: active.account,
            attempt: active.attempt,
            control: control(active.settings.audio),
        })
    }

    /// Leave on `channel`'s stage: on a joining stage, its Join is given up (and the call it
    /// started, if the SDK already answered); on the stage of the call you are in, that call is
    /// left and any Join on its way given up with it.
    fn leave_pressed(&mut self, account: AccountId, channel: Uuid) -> Effects<Effect> {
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
