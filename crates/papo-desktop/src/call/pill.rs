//! What the call pill and its card show (`docs/design.md` §17.3), read from [`CallState`]: the
//! client's call from anywhere but its own channel, who talks in it lately (held while the
//! pointer is on the pill or its card is open), its problem, your
//! microphone and sound, and, once it ended, how it ended and the retry it offers. Pure; the
//! drawing is `call_pill`'s and `call_card`'s.
//!
//! Only the client's call feeds it, never the shown server's rooms, so the pill says the same
//! on every server and account. The round trip is the card's alone: a pill that doesn't show it
//! doesn't change with it.

use papo_sdk::{
    AccountId, CallAttemptId, CallPhase, CallWarning, ConnectionQuality, MediaTransportState, Uuid,
};
use papo_sdk_ui::{ActiveCallView, VoiceCapability};

use super::shown::Person;
use super::{CallState, Ending, Retry};

/// The call pill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pill {
    /// A call under way.
    Call(PillCall),
    /// The client's last call ended and the ending still shows.
    Ended(PillEnding),
}

impl Pill {
    /// The pill as the one above the account draws it: nobody talking, no ring.
    pub(crate) fn without_talkers(self) -> Pill {
        match self {
            Pill::Call(call) => Pill::Call(PillCall {
                talkers: Vec::new(),
                ringed: false,
                ..call
            }),
            Pill::Ended(ending) => Pill::Ended(ending),
        }
    }
}

/// The pill of a call under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PillCall {
    pub(crate) account: AccountId,
    pub(crate) attempt: CallAttemptId,
    pub(crate) channel: Uuid,
    /// Who talks now (ringed), then who spoke in the last 8 s; never you, three at most.
    pub(crate) talkers: Vec<Person>,
    /// How many are in the call, you included: said after its name (§17.12).
    pub(crate) people: usize,
    /// Someone's talking ring shows: the collapsed pill's ring.
    pub(crate) ringed: bool,
    /// What replaces the talkers and the name, if anything.
    pub(crate) problem: Option<Problem>,
    /// Your microphone and sound, as you asked for them, and whether push to talk sends now.
    pub(crate) mic: super::shown::YourMic,
    /// Your camera is on.
    pub(crate) camera_on: bool,
    /// Someone else has a camera or a share on: the pill offers Video (§17.3).
    pub(crate) video_available: bool,
    /// Where the call shows besides the pill (the shell's choice, `call_presentation`).
    pub(crate) elsewhere: crate::call_presentation::Elsewhere,
    /// The stage's layout chosen on this device: the view button shows it while the call is
    /// shown here.
    pub(crate) stage_layout: crate::call_arrangement::CallLayout,
}

/// What is wrong with a call under way, as its pill says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    /// Not connected yet: "Connecting…" with the ring.
    Connecting,
    /// Connected, then the connection dropped and is coming back: "Reconnecting…" in `warning`.
    Reconnecting,
    /// Connected, but voice is likely breaking up or lagging (the SDK's connection quality):
    /// "Weak connection" in `warning`, without the ring: nothing is coming back.
    Weak,
}

impl Problem {
    /// What is wrong with `active` now, the strongest first: not connected yet, then the
    /// connection coming back, then a weak one. The pill and the stage say the same.
    pub(crate) fn of(active: &ActiveCallView) -> Option<Problem> {
        if active.phase != CallPhase::Connected {
            Some(Problem::Connecting)
        } else if active.transport == MediaTransportState::Disconnected
            || active.warnings.contains(&CallWarning::IceDisconnected)
        {
            Some(Problem::Reconnecting)
        } else if active.connection_quality == Some(ConnectionQuality::Weak) {
            Some(Problem::Weak)
        } else {
            None
        }
    }

    /// Whether the ring goes with it: while something is under way.
    pub(crate) fn ringed(self) -> bool {
        match self {
            Self::Connecting | Self::Reconnecting => true,
            Self::Weak => false,
        }
    }
}

/// The pill of a call that ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PillEnding {
    pub(crate) account: AccountId,
    pub(crate) attempt: CallAttemptId,
    pub(crate) channel: Uuid,
    pub(crate) ending: Ending,
    /// Try again or Rejoin, only where joining is allowed now.
    pub(crate) retry: Option<Retry>,
}

/// The call card's own lines, beyond the pill's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CallCard {
    /// The connection's round trip, once measured.
    pub(crate) round_trip_ms: Option<u32>,
    /// Everyone in the call, in the people list's order (`shown::listed`).
    pub(crate) people: Vec<Person>,
}

impl CallState {
    /// The call pill, while the window shows anything but the call's own channel: `stage` is
    /// the call channel whose stage shows, if one does (there the stage is the call).
    pub(crate) fn pill(&self, stage: Option<(AccountId, Uuid)>) -> Option<Pill> {
        if let Some(active) = self.active() {
            if stage == Some((active.account, active.channel)) {
                return None;
            }
            let people = self.people(active.account, active.channel);
            // Held under the pointer: the same people (while they are still in the call).
            let recent = match &self.held_talkers {
                Some(held) => held.clone(),
                None => self.talkers.recent(self.now),
            };
            let talkers = recent
                .into_iter()
                .filter_map(|user| people.iter().find(|person| person.user == user).cloned())
                .collect();
            let problem = Problem::of(active);
            return Some(Pill::Call(PillCall {
                account: active.account,
                attempt: active.attempt,
                channel: active.channel,
                talkers,
                people: people.len(),
                ringed: people.iter().any(|person| person.talking && !person.you),
                problem,
                mic: super::shown::YourMic::of(active),
                camera_on: active.settings.camera_on,
                video_available: people
                    .iter()
                    .any(|person| !person.you && (person.camera || person.sharing)),
                elsewhere: crate::call_presentation::Elsewhere::Pill,
                stage_layout: crate::call_arrangement::CallLayout::Automatic,
            }));
        }
        let ending = self.shown_ending()?;
        if stage == Some((ending.account, ending.channel)) {
            return None;
        }
        let said = Ending::of(ending.reason)?;
        let allowed = self.access(ending.account, ending.channel) == VoiceCapability::Allowed;
        Some(Pill::Ended(PillEnding {
            account: ending.account,
            attempt: ending.attempt,
            channel: ending.channel,
            ending: said,
            retry: said.retry().filter(|_| allowed),
        }))
    }

    /// The call card's lines for the call under way.
    pub(crate) fn card(&self) -> Option<CallCard> {
        let active = self.active()?;
        Some(CallCard {
            round_trip_ms: active.round_trip_ms,
            people: super::shown::listed(self.people(active.account, active.channel)),
        })
    }
}
