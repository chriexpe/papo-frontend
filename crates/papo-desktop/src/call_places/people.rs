//! Surfaces of avatars only (`docs/design.md` §17.12): a call's strip and a voice call's room of
//! avatars. Everyone contends for their places, by the SDK's slot rule; the last place past what
//! fits is "+n".
//!
//! Owns the keeper and what it placed; the surfaces' look is `call_stage`'s.

use std::time::Instant;

use papo_sdk::Uuid;
use papo_sdk_ui::{CallSlots, Contender, SlotKind, Talkers};

use crate::call::shown::Person;

/// A share already drawn in a video tile does not also promote its owner's avatar.
pub(super) fn avatar_kind(person: &Person, share_drawn: bool) -> SlotKind {
    if person.sharing && !share_drawn {
        SlotKind::Share
    } else if person.camera {
        SlotKind::Camera
    } else {
        SlotKind::Anyone
    }
}

/// Avatars only (a strip, a room of avatars): who shows, in their places, and how many fold
/// into the last place's "+n".
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PeoplePlacement {
    pub(crate) people: Vec<Uuid>,
    pub(crate) more: usize,
}

/// A surface of avatars only, kept between placements: everyone contends, by the same slot rule.
#[derive(Debug, Default)]
pub(crate) struct PeoplePlaces {
    slots: CallSlots<Uuid>,
    placed: Option<PeoplePlacement>,
    /// Counts the changes to `placed`, so the shell sees one without copying it.
    revision: u64,
}

impl PeoplePlaces {
    /// What was placed last; none while the surface isn't drawn.
    pub(crate) fn placed(&self) -> Option<&PeoplePlacement> {
        self.placed.as_ref()
    }

    /// How many times what was placed changed.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// The surface isn't drawn.
    pub(crate) fn forget(&mut self) {
        self.set_placed(None);
    }

    fn set_placed(&mut self, placed: Option<PeoplePlacement>) {
        if placed != self.placed {
            self.placed = placed;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Places `people` where `fits` avatars fit (the last one "+n" past that) at `now`;
    /// returns when the places would change by themselves.
    pub(crate) fn place(
        &mut self,
        people: &[Person],
        fits: usize,
        talkers: &Talkers,
        now: Instant,
    ) -> Option<Instant> {
        let contenders: Vec<Contender<Uuid>> = people
            .iter()
            .map(|person| Contender {
                key: person.user,
                user: person.user,
                kind: avatar_kind(person, false),
                yours: person.you,
            })
            .collect();
        let places = if people.len() > fits {
            fits.saturating_sub(1)
        } else {
            people.len()
        };
        let kept = self.slots.place(&contenders, places, talkers, now);
        self.set_placed(Some(PeoplePlacement {
            more: people.len() - kept.keys.len(),
            people: kept.keys,
        }));
        kept.next_change
    }
}
