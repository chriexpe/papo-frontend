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
    AccountId, AudioTarget, CallAttemptId, CallEnding, CallError, CallWarning, LocalAudio,
    PlaybackSettings, Uuid,
};
use papo_sdk_ui::{ActiveCallView, CallView, ClientCall, Talkers, VoiceCapability};
use rune::machine::Effects;

pub(crate) mod control;
mod ending;
mod events;
#[cfg(test)]
pub(crate) mod fixtures;
mod joins;
pub(crate) mod pill;
mod share_sound;
pub(crate) mod shown;
#[cfg(test)]
mod tests;
pub(crate) mod trace;
mod voice;
mod volumes;
pub(crate) mod watch;

pub(crate) use ending::{Ending, Retry, Setback};
pub(crate) use events::{Control, Effect, Event, PushToTalkInput};
pub(crate) use voice::{CallNotice, VoicePrefs};

/// What the shell keeps of the client's call and of the rooms it can see.
pub(crate) struct CallState {
    /// The client's call as `ClientCallService` last posted it.
    client: Option<ClientCall>,
    /// Each signed-in account's rooms and voice access, as its `CallService` last posted them.
    accounts: HashMap<AccountId, Arc<CallView>>,
    /// The projected participants shared by stage consumers between reducer events.
    active_people: std::cell::OnceCell<Arc<[shown::Person]>>,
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
    /// Whether the next Join arrives with the camera on (the stage's camera button); back to
    /// off after each Join, as the camera always starts off (§17.2).
    join_camera: bool,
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
    /// Each person's voice and share's sound volumes for you, remembered on this device
    /// (§17.6): only those set apart from full and unmuted.
    volumes: BTreeMap<AudioTarget, PlaybackSettings>,
    /// Whose shares' sound the call receives.
    share_sound: share_sound::ShareSound,
    /// Voice and video's volumes, processing and Join microphone.
    voice: VoicePrefs,
    /// The client's call's warnings as last seen: a notice is said when one appears.
    warned: Option<(CallAttemptId, Vec<CallWarning>)>,
    /// Who the call pill shows as talking, held while the pointer is on it or its card is
    /// open, so it doesn't grow or shrink under the pointer; their rings stay live.
    held_talkers: Option<Vec<Uuid>>,
    /// The order of a list of the call's people, held while the pointer is on it.
    held_order: Option<Vec<Uuid>>,
}

impl CallState {
    /// Who talks in the client's call, and who arrived when: what its places weigh.
    pub(crate) fn talkers(&self) -> &Talkers {
        &self.talkers
    }

    /// Whether a list of the call's people holds its order (`Event::OrderHeld`).
    pub(crate) fn order_held(&self) -> bool {
        self.held_order.is_some()
    }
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

impl CallState {
    /// Nothing posted yet; a Join arrives with the microphone on unless
    /// `join_mic_default` says off.
    pub(crate) fn new(join_mic_default: bool, now: Instant) -> CallState {
        CallState {
            client: None,
            accounts: HashMap::new(),
            active_people: std::cell::OnceCell::new(),
            talkers: Talkers::new(),
            room_talkers: HashMap::new(),
            now,
            join_mic: join_mic_default,
            join_mic_default,
            join_camera: false,
            joining: None,
            refused: None,
            seen_attempt: None,
            joins: 0,
            dismissed: None,
            last_audio: None,
            volumes: BTreeMap::new(),
            share_sound: share_sound::ShareSound::default(),
            voice: VoicePrefs {
                join_mic_off: !join_mic_default,
                ..VoicePrefs::default()
            },
            warned: None,
            held_talkers: None,
            held_order: None,
        }
    }

    /// Takes `event`, seen at `now`, and returns what the shell must do for it.
    pub(crate) fn step(&mut self, event: Event, now: Instant) -> Effects<Effect> {
        self.active_people.take();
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
            Event::JoinCameraPressed => {
                self.join_camera = !self.join_camera;
                Effects::none()
            }
            Event::CameraPressed => self.camera_control(),
            Event::MicPressed => self.control(|audio| Control::Mute(!audio.mic_muted())),
            Event::SoundPressed => self.control(|audio| Control::SoundOff(!audio.sound_off())),
            Event::PushToTalk(input) => self.control(|_| Control::PushToTalk(input)),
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
            Event::VolumeSet { target, playback } => self.volume_set(target, playback),
            Event::TalkersHeld(held) => {
                self.held_talkers = match (held, self.held_talkers.take()) {
                    (false, _) => None,
                    (true, Some(held)) => Some(held),
                    (true, None) => Some(self.talkers.recent(self.now)),
                };
                Effects::none()
            }
            Event::OrderHeld(order) => {
                // A list held already keeps its first order.
                self.held_order = order.map(|order| self.held_order.take().unwrap_or(order));
                Effects::none()
            }
            Event::VoiceSet(prefs) => self.voice_set(prefs),
            Event::DevicesChanged => self.devices_changed(),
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

    /// Whether the next Join arrives with the camera on.
    pub(crate) fn join_camera(&self) -> bool {
        self.join_camera
    }

    /// Who talks now (ringed) and who stopped within `Talkers`'s recency window, most recent
    /// first, never you.
    pub(crate) fn recent_talkers(&self) -> Vec<Uuid> {
        self.talkers.recent(self.now)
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
                effects.extend(self.share_sound_for(active));
                effects.extend(self.voice_for(active));
                effects.extend(self.notices_for(active));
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
                    // Joined as chosen: the next Join starts from the defaults again.
                    self.join_mic = self.join_mic_default;
                    self.join_camera = false;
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

    /// The camera control: off if the call's camera is on, else on.
    fn camera_control(&self) -> Effects<Effect> {
        let Some(active) = self.active() else {
            return Effects::none();
        };
        Effects::one(Effect::Control {
            account: active.account,
            attempt: active.attempt,
            control: Control::Camera(!active.settings.camera_on),
        })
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
