//! Who gets a place where a call has fewer places than people (`docs/design.md` §17.12): its
//! video tiles, the avatar row beside them, a strip of avatars. Every client lays its own
//! places out; which people fill them, and how they move, is the same everywhere.
//!
//! - **Rank:** shares first, then cameras, then voices (someone talking with the camera off),
//!   then anyone (where everyone contends, as in a row of avatars); within each, those talking
//!   first (the newest to start winning a tie), then yours, then the order people arrived in.
//! - **Voices come and go with their talking:** a voice is placed only while it talks, and
//!   gives its place up [`VOICE_SLOT_HOLD`] after it stops, so a pause between words moves
//!   nothing (Christian, 2026-12-06: the spotlight's 3 s).
//! - **Places hold still:** the first placement takes the best ranked and lays them out in the
//!   order they arrived; after that, everyone keeps their place. Someone gone frees theirs (the
//!   rest close up), a free place goes to the best ranked waiting, more places are added at the
//!   end, and fewer drop whoever is kept least (a lesser kind first, then who spoke longest ago).
//! - **One swap at a time:** someone waiting who starts talking (or a waiting kind above a
//!   place's own) takes, in place, the place of whoever spoke longest ago among those of their
//!   kind or below; nobody else moves. At most one swap every [`SLOT_SWAP_HOLD`], so the
//!   places never shuffle between words; a share swaps in at once. A swap still wanted after
//!   one is made says when it comes due.
//!
//! Pure and clock-injected, like [`Talkers`], which it reads for who spoke when and who arrived
//! first; it starts over when the call [`Talkers`] follows changes. Which people contend, and
//! for how many places, is the client's.

use super::talkers::{Followed, Spoke, Talkers};
use papo_sdk::Uuid;
use std::{
    cmp::Reverse,
    time::{Duration, Instant},
};

/// The least time between two swaps of a place (§17.12: the spotlight's hold).
pub const SLOT_SWAP_HOLD: Duration = Duration::from_secs(3);

/// How long a voice keeps its place after it stops talking (§17.12).
pub const VOICE_SLOT_HOLD: Duration = Duration::from_secs(3);

/// What a contender would show in a place, from least to most wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SlotKind {
    /// Their avatar, where everyone contends (a row of avatars, a strip): always placeable.
    Anyone,
    /// Their avatar, talking with the camera off: placeable only while talking (see the
    /// module).
    Voice,
    /// Their camera.
    Camera,
    /// Their shared screen.
    Share,
}

/// One contender for a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contender<K> {
    /// The place's content, as the client keys it (a person, or their camera or screen).
    pub key: K,
    /// Whose it is.
    pub user: Uuid,
    /// What it would show.
    pub kind: SlotKind,
    /// It is yours: ranked above others' of its kind who aren't talking.
    pub yours: bool,
}

/// The places as placed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed<K> {
    /// Who is in the places, in place order.
    pub keys: Vec<K>,
    /// When the places would change without a new placement (a swap waiting for its hold, a
    /// quiet voice's place running out), to place again then.
    pub next_change: Option<Instant>,
}

/// The places of one surface of one call, kept between placements.
#[derive(Clone, Debug)]
pub struct CallSlots<K> {
    followed: Option<Followed>,
    placed: Vec<K>,
    last_swap: Option<Instant>,
}

impl<K> Default for CallSlots<K> {
    fn default() -> Self {
        Self {
            followed: None,
            placed: Vec::new(),
            last_swap: None,
        }
    }
}

impl<K: Copy + Eq> CallSlots<K> {
    /// No places yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Places `contenders` in `room` places at `now`, from where they were (see the module).
    pub fn place(
        &mut self,
        contenders: &[Contender<K>],
        room: usize,
        talkers: &Talkers,
        now: Instant,
    ) -> Placed<K> {
        if self.followed != talkers.followed() {
            *self = Self {
                followed: talkers.followed(),
                ..Self::default()
            };
        }
        let find = |key: K| contenders.iter().find(|contender| contender.key == key);
        self.placed.retain(|key| {
            find(*key).is_some_and(|contender| {
                contender.kind != SlotKind::Voice
                    || voice_hold(talkers, contender.user, now) != VoiceHold::Gone
            })
        });
        self.shrink_to(room, contenders, talkers);
        let first = self.placed.is_empty();
        while self.placed.len() < room {
            let Some(best) = self.best_waiting(contenders, talkers) else {
                break;
            };
            self.placed.push(best.key);
        }
        if first {
            self.placed
                .sort_by_cached_key(|key| find(*key).map(|contender| arrival(contender, talkers)));
        }
        let swap_due = if self.placed.len() == room {
            self.swap(contenders, talkers, now)
        } else {
            None
        };
        // A quiet voice's place runs out without a new view.
        let voice_due = self
            .placed
            .iter()
            .filter_map(|key| find(*key))
            .filter(|contender| contender.kind == SlotKind::Voice)
            .filter_map(|contender| match voice_hold(talkers, contender.user, now) {
                VoiceHold::Until(until) => Some(until),
                VoiceHold::Talking | VoiceHold::Gone => None,
            })
            .min();
        Placed {
            keys: self.placed.clone(),
            next_change: [swap_due, voice_due].into_iter().flatten().min(),
        }
    }

    /// Whether `key` has a place, as last placed: a client counting the places its voices need
    /// counts a quiet voice only while it still holds one (a voice that stopped before it was
    /// placed is never placed).
    #[must_use]
    pub fn holds(&self, key: K) -> bool {
        self.placed.contains(&key)
    }

    /// `to` takes `from`'s place, nobody else moving, when `from` is placed and `to` isn't:
    /// the spotlight changed hands, and the picture it left goes where the new one was.
    pub fn hand_over(&mut self, from: K, to: K) {
        if self.placed.contains(&to) {
            return;
        }
        if let Some(place) = self.placed.iter_mut().find(|key| **key == from) {
            *place = to;
        }
    }

    /// Drops whoever is kept least until `room` places are left.
    fn shrink_to(&mut self, room: usize, contenders: &[Contender<K>], talkers: &Talkers) {
        while self.placed.len() > room {
            let least = self
                .placed
                .iter()
                .enumerate()
                .filter_map(|(index, key)| {
                    let contender = contenders.iter().find(|contender| contender.key == *key)?;
                    Some((index, kept(contender, talkers)))
                })
                .min_by_key(|(_, kept)| *kept)
                .map(|(index, _)| index);
            match least {
                Some(index) => {
                    self.placed.remove(index);
                }
                None => self.placed.truncate(room),
            }
        }
    }

    /// The best ranked contender without a place who may take one (a voice only while it
    /// talks).
    fn best_waiting<'a>(
        &self,
        contenders: &'a [Contender<K>],
        talkers: &Talkers,
    ) -> Option<&'a Contender<K>> {
        contenders
            .iter()
            .filter(|contender| !self.placed.contains(&contender.key))
            .filter(|contender| contender.kind != SlotKind::Voice || talking(contender, talkers))
            .max_by_key(|contender| rank(contender, talkers))
    }

    /// The swaps due at `now`: the best waiting takes, in place, the place of whoever spoke
    /// longest ago among those of their kind or below, when they talk and that one doesn't, or
    /// are of a wanted kind above it. At most one such swap every [`SLOT_SWAP_HOLD`], a share's
    /// at once. Returns when the next swap still wanted comes due, if one is.
    fn swap(
        &mut self,
        contenders: &[Contender<K>],
        talkers: &Talkers,
        now: Instant,
    ) -> Option<Instant> {
        // Each swap places someone better kept than who it replaces, so this ends; the bound
        // only guards it.
        for _ in 0..=contenders.len() {
            let (index, waiting) = self.wanted_swap(contenders, talkers)?;
            let due = self.last_swap.map(|at| at + SLOT_SWAP_HOLD);
            if waiting.kind != SlotKind::Share && due.is_some_and(|due| now < due) {
                return due;
            }
            self.placed[index] = waiting.key;
            self.last_swap = Some(now);
        }
        None
    }

    /// The swap wanted now, if any: where, and who takes the place.
    fn wanted_swap<'a>(
        &self,
        contenders: &'a [Contender<K>],
        talkers: &Talkers,
    ) -> Option<(usize, &'a Contender<K>)> {
        let waiting = self.best_waiting(contenders, talkers)?;
        let (index, victim) = self
            .placed
            .iter()
            .enumerate()
            .filter_map(|(index, key)| {
                let contender = contenders.iter().find(|contender| contender.key == *key)?;
                (contender.kind <= waiting.kind).then_some((index, contender))
            })
            .min_by_key(|(_, contender)| kept(contender, talkers))?;
        let wanted =
            waiting.kind > victim.kind || (talking(waiting, talkers) && !talking(victim, talkers));
        wanted.then_some((index, waiting))
    }
}

/// How someone talking with the camera off holds a place at a given time (§17.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceHold {
    /// While they talk.
    Talking,
    /// Until then: [`VOICE_SLOT_HOLD`] after they stopped.
    Until(Instant),
    /// Not at all: quiet for [`VOICE_SLOT_HOLD`], or never talked.
    Gone,
}

/// How `user`, with the camera off, holds a place at `now`: a client that counts the places
/// its voices need asks this (and, for [`VoiceHold::Until`], [`CallSlots::holds`]), so its
/// count and [`CallSlots`] agree.
#[must_use]
pub fn voice_hold(talkers: &Talkers, user: Uuid, now: Instant) -> VoiceHold {
    match talkers.spoke(user) {
        Spoke::Talking(_) => VoiceHold::Talking,
        Spoke::Stopped(at) if now < at + VOICE_SLOT_HOLD => VoiceHold::Until(at + VOICE_SLOT_HOLD),
        Spoke::Stopped(_) | Spoke::Never => VoiceHold::Gone,
    }
}

/// Whether a contender is talking now.
fn talking<K>(contender: &Contender<K>, talkers: &Talkers) -> bool {
    matches!(talkers.spoke(contender.user), Spoke::Talking(_))
}

/// How wanted a contender is for a place: kind, then talking (the newest to start first), then
/// yours, then the earliest to arrive.
fn rank<K>(
    contender: &Contender<K>,
    talkers: &Talkers,
) -> (SlotKind, Option<Instant>, bool, Reverse<usize>) {
    let talking_since = match talkers.spoke(contender.user) {
        Spoke::Talking(since) => Some(since),
        Spoke::Never | Spoke::Stopped(_) => None,
    };
    (
        contender.kind,
        talking_since,
        contender.yours,
        Reverse(arrival(contender, talkers)),
    )
}

/// How strongly a contender keeps the place they have: kind, then how lately they spoke, then
/// yours, then the earliest to arrive. The least kept gives their place up first.
fn kept<K>(contender: &Contender<K>, talkers: &Talkers) -> (SlotKind, Spoke, bool, Reverse<usize>) {
    (
        contender.kind,
        talkers.spoke(contender.user),
        contender.yours,
        Reverse(arrival(contender, talkers)),
    )
}

/// Where a contender stands in the order people arrived in; someone the talkers haven't seen
/// yet comes last.
fn arrival<K>(contender: &Contender<K>, talkers: &Talkers) -> usize {
    talkers.arrival(contender.user).unwrap_or(usize::MAX)
}

#[cfg(test)]
#[path = "slots/tests.rs"]
mod tests;
