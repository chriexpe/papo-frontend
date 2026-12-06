//! What a call channel's stage and its rows in the channel list show (`docs/design.md` §17.1,
//! §17.2), read from [`CallState`]: who is in the room, who talks, their marks and cameras,
//! whether you are in, joining or outside, your camera, and what to say. Pure; the drawing is `call_stage`'s and
//! `channel_pane`'s.

use papo_sdk::{AccountId, CameraTransmission, LocalAudio, ScreenTransmission, ServerId, Uuid};
use papo_sdk_ui::{ActiveCallView, Talkers, VoiceCapability};

use super::pill::Problem;
use super::{CallState, Setback};

/// One person in a room.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts of a person (you, talking, camera, sharing), not a mode"
)]
pub(crate) struct Person {
    pub(crate) user: Uuid,
    /// Their nickname, else username, once the account's resources name them.
    pub(crate) name: Option<String>,
    /// It is you ("You" on the stage).
    pub(crate) you: bool,
    /// Their talking ring shows (held 300 ms after the voice, never on a muted person).
    pub(crate) talking: bool,
    /// Whether they can be heard, and hear.
    pub(crate) audio: PersonAudio,
    /// Their camera is on (yours: as you asked; others': as the server announces it). Only in
    /// the call you are in: outside it nobody's video shows (§17.2).
    pub(crate) camera: bool,
    /// They share their screen (yours: as you asked, starting or sent; others': as the server
    /// announces it). Only in the call you are in.
    pub(crate) sharing: bool,
}

/// `people` in the people list's order (§17.12), which the call card keeps too: those talking
/// first, then A–Z by name (case aside), anyone without a name before them; ties by ID.
pub(crate) fn listed(mut people: Vec<Person>) -> Vec<Person> {
    people.sort_by_cached_key(|person| {
        (
            !person.talking,
            person.name.as_deref().map(str::to_lowercase),
            person.user,
        )
    });
    people
}

/// Whether you share your screen in the call `people` are in.
pub(crate) fn you_share(people: &[Person]) -> bool {
    people.iter().any(|person| person.you && person.sharing)
}

/// Whether a person can be heard and hear the call, as far as is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PersonAudio {
    /// Their microphone is on, or not known to be off (cold presence, B-039).
    Heard,
    /// Their microphone is off.
    MicOff,
    /// Their sound is off, so their microphone is too: yours only, as the server doesn't carry
    /// anyone else's (B-040).
    SoundOff,
}

impl PersonAudio {
    /// Their microphone is off (also while their sound is).
    pub(crate) fn mic_off(self) -> bool {
        self != PersonAudio::Heard
    }

    /// Their sound is off.
    pub(crate) fn sound_off(self) -> bool {
        self == PersonAudio::SoundOff
    }

    /// Someone else's, from the server's microphone flag.
    fn of_device(muted: bool) -> PersonAudio {
        if muted {
            PersonAudio::MicOff
        } else {
            PersonAudio::Heard
        }
    }
}

/// A call channel's stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// You are not in it: who is (nobody: the 64 pt stage), Join if you may, and what to say.
    Outside {
        people: Vec<Person>,
        join: Option<JoinControls>,
        setback: Option<Setback>,
    },
    /// A Join on its way, before the call shows: who is there, "Connecting…" and Leave.
    Joining { people: Vec<Person> },
    /// You are in it.
    Inside {
        people: Vec<Person>,
        /// What is wrong with the call, as the pill says it: Connecting and Reconnecting with
        /// the ring, Weak connection without.
        problem: Option<Problem>,
        /// Your microphone and sound, as you asked for them, and whether push to talk sends now.
        mic: YourMic,
        /// Your camera.
        camera: YourCamera,
        /// Your screen, while you share it: starting (the server hasn't received it yet), sent,
        /// or paused for the connection.
        share: Option<ScreenTransmission>,
    },
}

/// Your microphone in the call you are in, as its controls show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct YourMic {
    /// Your microphone and sound, as you asked for them.
    pub(crate) audio: LocalAudio,
    /// Push to talk sends it now (its key held, or its release delay running): the button
    /// wears the speaking ring (Christian, 2026-12-02). Never in voice activity, which sends
    /// whenever the microphone is on.
    pub(crate) pushing: bool,
}

impl YourMic {
    /// `active`'s microphone.
    pub(crate) fn of(active: &ActiveCallView) -> YourMic {
        YourMic {
            audio: active.settings.audio,
            pushing: active.settings.input.mode == papo_sdk::InputMode::PushToTalk
                && active.mic_transmission == papo_sdk::MicTransmission::Sending,
        }
    }
}

/// Your camera in the call you are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct YourCamera {
    /// You turned it on.
    pub(crate) on: bool,
    /// While on: starting (the server hasn't received it yet), sent, or paused for the
    /// connection. `None` until the engine says, and while off.
    pub(crate) transmission: Option<CameraTransmission>,
}

impl Stage {
    /// Who is on it.
    pub(crate) fn people(&self) -> &[Person] {
        match self {
            Stage::Outside { people, .. }
            | Stage::Joining { people }
            | Stage::Inside { people, .. } => people,
        }
    }

    /// Your share, while you share in the call it shows: how it is sent.
    pub(crate) fn your_share(&self) -> Option<ScreenTransmission> {
        match self {
            Stage::Inside { share, .. } => *share,
            Stage::Outside { .. } | Stage::Joining { .. } => None,
        }
    }

    /// Whether anyone's video shows on it: the video stage rather than the strip.
    pub(crate) fn has_video(&self) -> bool {
        match self {
            Stage::Inside { people, .. } => {
                people.iter().any(|person| person.camera || person.sharing)
            }
            Stage::Outside { .. } | Stage::Joining { .. } => false,
        }
    }
}

/// The controls before Join: how you arrive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct JoinControls {
    /// The call is joined with the microphone on.
    pub(crate) mic_on: bool,
    /// The call is joined with the camera on.
    pub(crate) camera_on: bool,
}

impl CallState {
    /// `channel`'s stage, as `account` sees it.
    pub(crate) fn stage(&self, account: AccountId, channel: Uuid) -> Stage {
        if let Some(active) = self.active_on(account, channel) {
            return Stage::Inside {
                people: self.people(account, channel),
                problem: Problem::of(active),
                mic: YourMic::of(active),
                camera: YourCamera {
                    on: active.settings.camera_on,
                    transmission: active.camera_transmission,
                },
                share: active.screen_share,
            };
        }
        let people = self.people(account, channel);
        let joining = self
            .joining
            .is_some_and(|joining| joining.account == account && joining.channel == channel);
        if joining {
            return Stage::Joining { people };
        }
        let access = self.access(account, channel);
        let join = (access == VoiceCapability::Allowed).then_some(JoinControls {
            mic_on: self.join_mic,
            camera_on: self.join_camera,
        });
        let setback = if access == VoiceCapability::Denied {
            Some(Setback::CantJoin)
        } else {
            self.setback(account, channel)
        };
        Stage::Outside {
            people,
            join,
            setback,
        }
    }

    /// Who is in `channel`'s room as `account` sees it, others first and you last; the call's
    /// own view while you are in it.
    pub(crate) fn people(&self, account: AccountId, channel: Uuid) -> Vec<Person> {
        let mut people: Vec<Person> = if let Some(active) = self.active_on(account, channel) {
            let ringed = self.talkers.ringed(self.now);
            let audio = active.settings.audio;
            active
                .participants
                .iter()
                .map(|participant| {
                    let you = participant.user == account.user();
                    Person {
                        user: participant.user,
                        name: participant
                            .nickname
                            .clone()
                            .or_else(|| participant.username.clone()),
                        you,
                        talking: ringed.contains(&participant.user),
                        audio: match (you, audio) {
                            (true, LocalAudio::SoundOff { .. }) => PersonAudio::SoundOff,
                            (true, _) => PersonAudio::of_device(audio.mic_muted()),
                            (false, _) => PersonAudio::of_device(
                                participant.device.is_some_and(|device| device.muted),
                            ),
                        },
                        camera: if you {
                            active.settings.camera_on
                        } else {
                            participant.device.is_some_and(|device| device.camera_on)
                        },
                        sharing: if you {
                            active.screen_share.is_some()
                        } else {
                            participant
                                .device
                                .is_some_and(|device| device.screen_sharing)
                        },
                    }
                })
                .collect()
        } else {
            let Some(room) = self
                .account(account)
                .and_then(|view| view.rooms.get(&channel))
            else {
                return Vec::new();
            };
            let ringed = self
                .room_talkers
                .get(&(account, channel))
                .map(|talkers| talkers.ringed(self.now))
                .unwrap_or_default();
            room.participants
                .iter()
                .map(|participant| Person {
                    user: participant.user,
                    name: participant
                        .nickname
                        .clone()
                        .or_else(|| participant.username.clone()),
                    you: participant.user == account.user(),
                    talking: ringed.contains(&participant.user),
                    audio: PersonAudio::of_device(
                        participant.device.is_some_and(|device| device.muted),
                    ),
                    camera: false,
                    sharing: false,
                })
                .collect()
        };
        // Stable: nobody moves while talking; you go last, as the strip shows you.
        people.sort_by_key(|person| person.you);
        people
    }

    /// Who is in `channel`'s room as `account` sees it, in the people list's order
    /// ([`listed`]), or in the order held while the pointer is on a list (newcomers after).
    pub(crate) fn listed(&self, account: AccountId, channel: Uuid) -> Vec<Person> {
        let mut people = listed(self.people(account, channel));
        if let Some(held) = &self.held_order {
            // Stable: those not in the held order keep the list's order, after it.
            people.sort_by_key(|person| {
                held.iter()
                    .position(|user| *user == person.user)
                    .unwrap_or(usize::MAX)
            });
        }
        people
    }

    /// How many are in `channel`'s room as `account` sees it (the call's own view while you are
    /// in it): [`CallState::people`]'s length, without building them.
    pub(crate) fn count(&self, account: AccountId, channel: Uuid) -> usize {
        if let Some(active) = self.active_on(account, channel) {
            return active.participants.len();
        }
        self.account(account)
            .and_then(|view| view.rooms.get(&channel))
            .map_or(0, |room| room.participants.len())
    }

    /// Who is ringed now in each room `account` watches without being in it, by channel: what
    /// a ring's hold running out changes under the call channels in the list.
    pub(crate) fn room_rings(&self, account: AccountId) -> Vec<(Uuid, Vec<Uuid>)> {
        let mut rings: Vec<(Uuid, Vec<Uuid>)> = self
            .room_talkers
            .iter()
            .filter(|((owner, _), _)| *owner == account)
            .map(|((_, channel), talkers)| {
                (*channel, talkers.ringed(self.now).into_iter().collect())
            })
            .collect();
        rings.sort_unstable();
        rings
    }

    /// The server of the call you are in, for its rail tile's disc.
    pub(crate) fn call_server(&self) -> Option<ServerId> {
        self.active().map(|active| active.account.server())
    }

    /// The call under way on `account` and `channel`, if that is where it is.
    /// Who talks in `channel`'s room as `account` sees it, and who arrived when: the call's own
    /// while you are in it, else the room's as watched.
    pub(crate) fn talkers_of(&self, account: AccountId, channel: Uuid) -> Option<&Talkers> {
        if self.active_on(account, channel).is_some() {
            return Some(&self.talkers);
        }
        self.room_talkers.get(&(account, channel))
    }

    fn active_on(&self, account: AccountId, channel: Uuid) -> Option<&ActiveCallView> {
        self.active()
            .filter(|active| active.account == account && active.channel == channel)
    }

    /// What to say on `channel`'s stage after a Join there didn't hold: a refusal before any
    /// call started, else the ending the SDK kept of the client's last call, until put away.
    fn setback(&self, account: AccountId, channel: Uuid) -> Option<Setback> {
        if let Some(refused) = self
            .refused
            .filter(|refused| refused.account == account && refused.channel == channel)
        {
            return Setback::of_refusal(refused.error);
        }
        self.shown_ending()
            .filter(|ending| ending.account == account && ending.channel == channel)
            .and_then(|ending| Setback::of_ending(ending.reason))
    }
}

#[cfg(test)]
mod tests {
    use papo_sdk::{CallPhase, InputMode, LocalAudio, MicTransmission};
    use papo_sdk_ui::ClientCall;

    use super::YourMic;
    use crate::call::fixtures::{active, channel, me};

    #[test]
    fn the_microphone_wears_the_ring_only_while_push_to_talk_sends_it() {
        let ClientCall::Active(mut call) = active(
            me(),
            1,
            channel(1),
            CallPhase::Connected,
            LocalAudio::Live,
            &[2],
            &[],
        ) else {
            panic!("an active call");
        };
        call.mic_transmission = MicTransmission::Sending;
        assert!(
            !YourMic::of(&call).pushing,
            "voice activity sends whenever it's on"
        );
        call.settings.input.mode = InputMode::PushToTalk;
        assert!(YourMic::of(&call).pushing);
        call.mic_transmission = MicTransmission::Waiting;
        assert!(!YourMic::of(&call).pushing);
    }
}
