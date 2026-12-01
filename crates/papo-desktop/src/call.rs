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
//! Visiting a call channel is not joining it: nothing here joins except [`Event::JoinPressed`]
//! and the pill's [`Event::RetryPressed`] (Try again, Rejoin).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;

use papo_sdk::{
    AccountId, AudioTarget, CallAttemptId, CallEnding, CallError, CallSettings, LocalAudio,
    PlaybackSettings, Uuid,
};
use papo_sdk_ui::{ActiveCallView, CallView, ClientCall, Talkers, VoiceCapability};
use rune::machine::Effects;

pub(crate) mod control;
mod ending;
#[cfg(test)]
pub(crate) mod fixtures;
mod joins;
pub(crate) mod pill;
pub(crate) mod shown;
#[cfg(test)]
mod tests;
pub(crate) mod trace;
mod volumes;
pub(crate) mod watch;

pub(crate) use ending::{Ending, Retry, Setback};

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
    /// The ending put away (✕, Try again, Rejoin, or moving on): the SDK keeps it until the
    /// next attempt, but it no longer shows.
    dismissed: Option<(AccountId, CallAttemptId)>,
    /// The client's call's microphone and sound as last seen, for its Rejoin.
    last_audio: Option<(CallAttemptId, LocalAudio)>,
    /// Each person's volume for you, remembered on this device (§17.6): only those set apart
    /// from full and unmuted.
    volumes: BTreeMap<Uuid, PlaybackSettings>,
    /// Who the call pill shows as talking, held while the pointer is on it or its card is
    /// open, so it doesn't grow or shrink under the pointer; their rings stay live.
    held_talkers: Option<Vec<Uuid>>,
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
    /// Try again or Rejoin on the pill of the ending of `account`'s `attempt`.
    RetryPressed {
        account: AccountId,
        attempt: CallAttemptId,
    },
    /// ✕ on the pill of the ending of `account`'s `attempt`.
    EndingDismissed {
        account: AccountId,
        attempt: CallAttemptId,
    },
    /// The window moved to another conversation, from call channel `from`'s stage if it was
    /// one.
    MovedOn { from: Option<(AccountId, Uuid)> },
    /// The pointer came onto the call pill or its card opened (`true`), or both are over: who
    /// it shows as talking holds until then.
    TalkersHeld(bool),
    /// A person's volume for you, set in their menu.
    VolumeSet {
        user: Uuid,
        playback: PlaybackSettings,
    },
    /// Time passed: a ring's hold or a recent talker's window may have run out.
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
    /// Play a person's microphone at this gain and mute for you.
    Playback {
        target: AudioTarget,
        playback: PlaybackSettings,
    },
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
            dismissed: None,
            last_audio: None,
            volumes: BTreeMap::new(),
            held_talkers: None,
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
            Event::RetryPressed { account, attempt } => self.retry_pressed(account, attempt),
            Event::EndingDismissed { account, attempt } => {
                self.ending_dismissed(account, attempt);
                Effects::none()
            }
            Event::MovedOn { from } => {
                self.moved_on(from);
                Effects::none()
            }
            Event::VolumeSet { user, playback } => self.volume_set(user, playback),
            Event::TalkersHeld(held) => {
                self.held_talkers = match (held, self.held_talkers.take()) {
                    (false, _) => None,
                    (true, Some(held)) => Some(held),
                    (true, None) => Some(self.talkers.recent(self.now)),
                };
                Effects::none()
            }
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

    /// The SDK's retained ending of the client's last call, unless it was put away.
    pub(crate) fn shown_ending(&self) -> Option<&CallEnding> {
        match &self.client {
            Some(ClientCall::Ended(ending))
                if self.dismissed != Some((ending.account, ending.attempt)) =>
            {
                Some(ending)
            }
            _ => None,
        }
    }

    /// Whether `account` may join `channel` now, as live as its voice access.
    pub(crate) fn access(&self, account: AccountId, channel: Uuid) -> VoiceCapability {
        self.account(account)
            .and_then(|view| view.voice_access.get(&channel).copied())
            .unwrap_or(VoiceCapability::Unknown)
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
    /// of `shown` (the account whose channels the list shows); and, while the call pill shows
    /// its recent talkers (`recent_shown`), when one of them goes. Rooms elsewhere wait for
    /// their next view.
    pub(crate) fn next_change(
        &self,
        shown: Option<AccountId>,
        recent_shown: bool,
    ) -> Option<Instant> {
        let call = match (self.active().is_some(), recent_shown) {
            (false, _) => None,
            (true, false) => self.talkers.next_ring_change(self.now),
            (true, true) => self.talkers.next_change(self.now),
        };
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
                self.last_audio = Some((active.attempt, active.settings.audio));
                effects.extend(self.volumes_for(active));
                if self.seen_attempt != Some(active.attempt) {
                    self.seen_attempt = Some(active.attempt);
                    // A hold never outlives its call.
                    self.held_talkers = None;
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
}
