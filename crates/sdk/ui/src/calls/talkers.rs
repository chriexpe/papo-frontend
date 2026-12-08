//! Who is talking, as people see it: the server's speaking set, held briefly so a ring never
//! flickers between words, and the recent talkers a call's pill shows. And what a call's slots
//! weigh (`slots`, `docs/design.md` §17.12): when each person last spoke, and the order people
//! arrived in, as seen in this call (the server says no join time: those already there at the
//! first view go in user-ID order, later arrivals after them as they come).
//!
//! Pure and clock-injected: the client feeds each call view (or each view of a room it watches
//! without joining) with the time it saw it, and asks when the answer next changes to schedule
//! its own redraw. No timers or tasks here. The
//! speaking set itself is the SDK's (`SpeakingState`); how a ring or a pill looks is the client's.

use super::{ActiveCallView, VoiceRoomView};
use papo_sdk::{CallAttemptId, SpeakingState, Uuid, VoiceDeviceState};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

/// How long a ring stays after the server stops selecting someone, so it never flickers
/// between words (`docs/design.md` §17.2).
pub const TALKING_RING_HOLD: Duration = Duration::from_millis(300);

/// How long someone who stopped talking stays among the recent talkers (§17.3).
pub const RECENT_TALKER_WINDOW: Duration = Duration::from_secs(8);

/// At most this many recent talkers are shown (§17.3).
pub const MAX_RECENT_TALKERS: usize = 3;

/// One person's talking, as tracked. Deadlines start when they stop: a long stretch of talking
/// with no new view still leaves its full hold and window afterwards.
#[derive(Clone, Copy, Debug)]
enum Talk {
    /// The server selects them now, and they are not muted; since the view in which they started.
    Talking { since: Instant },
    /// No longer selected since `stopped_at`.
    Quiet {
        /// The view in which they stopped (or muted).
        stopped_at: Instant,
        /// When their ring goes: the hold after stopping, or at once when they muted.
        ring_until: Instant,
    },
}

impl Talk {
    /// The state after a view in which they are `selected` (and not muted) or not.
    fn next(self, selected: bool, muted: bool, now: Instant) -> Self {
        match (self, selected) {
            (Self::Talking { since }, true) => Self::Talking { since },
            (Self::Quiet { .. }, true) => Self::Talking { since: now },
            (Self::Talking { .. }, false) => Self::Quiet {
                stopped_at: now,
                ring_until: if muted { now } else { now + TALKING_RING_HOLD },
            },
            (
                Self::Quiet {
                    stopped_at,
                    ring_until,
                },
                false,
            ) => Self::Quiet {
                stopped_at,
                // Never a ring on a muted person: a hold still running ends now.
                ring_until: if muted {
                    ring_until.min(now)
                } else {
                    ring_until
                },
            },
        }
    }

    fn ringed(self, now: Instant) -> bool {
        match self {
            Self::Talking { .. } => true,
            Self::Quiet { ring_until, .. } => now < ring_until,
        }
    }

    fn recent(self, now: Instant) -> bool {
        match self {
            Self::Talking { .. } => true,
            Self::Quiet { stopped_at, .. } => now < stopped_at + RECENT_TALKER_WINDOW,
        }
    }
}

/// When someone last spoke, as a call's slots weigh it: never (since this call or room was
/// followed), when they stopped, or talking since when. Orders from longest ago to now: never,
/// then stopped earliest first, then talking (the latest to start last).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Spoke {
    /// Not since this call or room was followed.
    Never,
    /// Quiet since this time.
    Stopped(Instant),
    /// Talking since this time.
    Talking(Instant),
}

/// Whom a [`Talkers`] follows: one call attempt, or one room watched without joining it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Followed {
    Attempt(CallAttemptId),
    Room(Uuid),
}

/// Speaking state over time for one call attempt, or one voice room.
#[derive(Clone, Debug, Default)]
pub struct Talkers {
    followed: Option<Followed>,
    me: Option<Uuid>,
    talks: BTreeMap<Uuid, Talk>,
    /// Who is there, in the order they arrived as seen.
    arrived: Vec<Uuid>,
}

impl Talkers {
    /// Starts with nobody talking.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes in `view`, seen at `now`. A new attempt starts over. A muted person's ring ends at
    /// once; someone who left is forgotten.
    pub fn observe(&mut self, view: &ActiveCallView, now: Instant) {
        self.follow(Followed::Attempt(view.attempt), Some(view.account.user()));
        let people = view
            .participants
            .iter()
            .map(|participant| (participant.user, participant.device, participant.speaking));
        self.take(people, now);
    }

    /// Takes in `room`, a voice room watched without joining it (a channel's people in the
    /// list, a stage before Join), seen at `now`, as [`Talkers::observe`] takes a call: the
    /// same hold, so a ring never flickers there either. A different room starts over.
    pub fn observe_room(&mut self, room: &VoiceRoomView, now: Instant) {
        self.follow(Followed::Room(room.channel), None);
        let people = room
            .participants
            .iter()
            .map(|participant| (participant.user, participant.device, participant.speaking));
        self.take(people, now);
    }

    /// Follows `followed` from now on, starting over if it is new; `me` is never a recent
    /// talker.
    fn follow(&mut self, followed: Followed, me: Option<Uuid>) {
        if self.followed != Some(followed) {
            self.followed = Some(followed);
            self.talks.clear();
            self.arrived.clear();
        }
        self.me = me;
    }

    /// Takes in who is there now, with their device and the server's speaking state.
    fn take(
        &mut self,
        people: impl Iterator<Item = (Uuid, Option<VoiceDeviceState>, SpeakingState)>,
        now: Instant,
    ) {
        let people: Vec<_> = people.collect();
        let present: BTreeSet<Uuid> = people.iter().map(|(user, _, _)| *user).collect();
        self.talks.retain(|user, _| present.contains(user));
        self.arrived.retain(|user| present.contains(user));
        // Whoever is new comes after everyone already there; several at once in ID order.
        for user in &present {
            if !self.arrived.contains(user) {
                self.arrived.push(*user);
            }
        }
        for (user, device, speaking) in people {
            let muted = device.is_some_and(|device| device.muted);
            let selected = speaking == SpeakingState::Selected && !muted;
            match self.talks.get_mut(&user) {
                Some(talk) => *talk = talk.next(selected, muted, now),
                None if selected => {
                    self.talks.insert(user, Talk::Talking { since: now });
                }
                None => {}
            }
        }
    }

    /// Everyone whose ring shows at `now`, you included: talking, or within the hold.
    #[must_use]
    pub fn ringed(&self, now: Instant) -> BTreeSet<Uuid> {
        self.talks
            .iter()
            .filter(|(_, talk)| talk.ringed(now))
            .map(|(&user, _)| user)
            .collect()
    }

    /// The recent talkers a pill shows at `now`, never you: those ringed first, then those who
    /// stopped in the last [`RECENT_TALKER_WINDOW`], most recent first, at most
    /// [`MAX_RECENT_TALKERS`].
    #[must_use]
    pub fn recent(&self, now: Instant) -> Vec<Uuid> {
        let mut recent: Vec<(bool, Option<Instant>, Uuid)> = self
            .talks
            .iter()
            .filter(|(user, talk)| Some(**user) != self.me && talk.recent(now))
            .map(|(&user, talk)| {
                let stopped_at = match talk {
                    Talk::Talking { .. } => None,
                    Talk::Quiet { stopped_at, .. } => Some(*stopped_at),
                };
                (talk.ringed(now), stopped_at, user)
            })
            .collect();
        // Ringed first; then talking before quiet (`None` last here, so reversed), the most
        // recently stopped first; ties keep the user order, so the pill holds still.
        recent.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| match (a.1, b.1) {
                    (None, None) => std::cmp::Ordering::Equal,
                    (None, Some(_)) => std::cmp::Ordering::Less,
                    (Some(_), None) => std::cmp::Ordering::Greater,
                    (Some(a), Some(b)) => b.cmp(&a),
                })
                .then(a.2.cmp(&b.2))
        });
        recent
            .into_iter()
            .take(MAX_RECENT_TALKERS)
            .map(|(_, _, user)| user)
            .collect()
    }

    /// When `ringed` next changes without a new view, if it will: the earliest ring hold still
    /// running after `now`. For a client that shows rings but not (yet) the recent talkers, so it
    /// never wakes for a recency window nobody sees.
    #[must_use]
    pub fn next_ring_change(&self, now: Instant) -> Option<Instant> {
        self.talks
            .values()
            .filter_map(|talk| match *talk {
                Talk::Talking { .. } => None,
                Talk::Quiet { ring_until, .. } => Some(ring_until),
            })
            .filter(|&at| at > now)
            .min()
    }

    /// When `user` last spoke in what is followed ([`Spoke::Never`] for someone not there).
    #[must_use]
    pub fn spoke(&self, user: Uuid) -> Spoke {
        match self.talks.get(&user) {
            None => Spoke::Never,
            Some(Talk::Talking { since }) => Spoke::Talking(*since),
            Some(Talk::Quiet { stopped_at, .. }) => Spoke::Stopped(*stopped_at),
        }
    }

    /// Where `user` stands in the order people arrived in, first at 0; none for someone not
    /// there.
    #[must_use]
    pub fn arrival(&self, user: Uuid) -> Option<usize> {
        self.arrived.iter().position(|arrived| *arrived == user)
    }

    /// What is followed now: a call's slots start over when it changes.
    pub(super) fn followed(&self) -> Option<Followed> {
        self.followed
    }

    /// When `ringed` or `recent` next changes without a new view, if they will: the earliest
    /// ring hold or recent window still running after `now`.
    #[must_use]
    pub fn next_change(&self, now: Instant) -> Option<Instant> {
        self.talks
            .values()
            .flat_map(|talk| match *talk {
                Talk::Talking { .. } => [None, None],
                Talk::Quiet {
                    stopped_at,
                    ring_until,
                } => [Some(ring_until), Some(stopped_at + RECENT_TALKER_WINDOW)],
            })
            .flatten()
            .filter(|&at| at > now)
            .min()
    }
}

#[cfg(test)]
#[path = "talkers/tests.rs"]
pub(super) mod tests;
