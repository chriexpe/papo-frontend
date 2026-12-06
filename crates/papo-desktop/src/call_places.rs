//! Who is where on a surface of the client's call (`docs/design.md` §17.12): the plan for its
//! room (`call_scene`), filled by the SDK's slot rule (`CallSlots`), kept between placements so
//! nobody moves but by the rule. One per surface: the stage (its channel's, or brought here;
//! never both) and the call viewer.
//!
//! - **Video tiles** (cameras and shares) are at most as many as the call receives at once (the
//!   engine's receive slots), the spotlit picture among them; yours cost nothing (your camera is
//!   your own preview, your share a card) and come first. Voices (talking with the camera off)
//!   take the places left, counted for as long as the slot rule holds theirs.
//! - **A new spotlit picture** swaps places with the one it replaces; nobody else moves.
//! - **The avatar row** holds everyone else, as many as fit, the last place "+n" past that.
//! - **Automatic's reading** (grid or spotlight) holds [`SLOT_SWAP_HOLD`] once changed, so it
//!   never flips between words; a new room or a layout picked reads it again at once.
//!
//! Owns the keepers and the placement; the views draw what was placed, video interest follows
//! it, and the shell places again on the call's posts, a measured room, a pick and the next
//! change it is told.

use std::time::Instant;

use papo_sdk::{Uuid, VideoKind};
use papo_sdk_ui::{CallSlots, Contender, SLOT_SWAP_HOLD, SlotKind, Talkers};

use contenders::{earns, everyone_in_order, video_contenders, voice_contenders};

use crate::call::shown::Person;
use crate::call_arrangement::{Arrangement, CallLayout};
use crate::call_layout::Room;
use crate::call_scene::{Counts, Plan, Reading, Surface, Wanted, plan, reading};
use crate::call_spotlight::TileKey;

/// What a surface draws, once placed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placement {
    pub(crate) surface: Surface,
    pub(crate) plan: Plan,
    /// The spotlit picture; none in a grid.
    pub(crate) spotlit: Option<TileKey>,
    /// The other tiles, in their places.
    pub(crate) tiles: Vec<TileKey>,
    /// The avatar row's people, in their places, and how many fold into its "+n".
    pub(crate) row: Vec<Uuid>,
    pub(crate) more: usize,
}

impl Placement {
    /// The tiles drawn: the spotlit picture, then the others in their places.
    pub(crate) fn drawn(&self) -> Vec<TileKey> {
        self.spotlit
            .into_iter()
            .chain(self.tiles.iter().copied())
            .collect()
    }
}

/// What a surface is placed from.
pub(crate) struct Input<'a> {
    pub(crate) surface: Surface,
    pub(crate) room: Room,
    pub(crate) people: &'a [Person],
    pub(crate) chosen: CallLayout,
    /// The picture spotlit by hand, or the newest share's: it stays spotlit in any layout.
    pub(crate) pinned: Option<TileKey>,
    /// The picture featured (the speaker's): spotlit unless the room reads as a grid.
    pub(crate) featured: Option<TileKey>,
    /// How many videos the call receives at once.
    pub(crate) received: usize,
}

/// The client's call's surfaces that place people.
#[derive(Debug, Default)]
pub(crate) struct CallPlaces {
    /// The stage: its channel's, or brought here.
    pub(crate) stage: SurfacePlaces,
    /// The call viewer.
    pub(crate) viewer: SurfacePlaces,
    /// The stage's strip of avatars (any call channel's, joined or not).
    pub(crate) strip: PeoplePlaces,
    /// The voice-only stage grown into its room of avatars.
    pub(crate) voice: PeoplePlaces,
}

impl CallPlaces {
    /// Changes whenever anything placed on any surface does.
    pub(crate) fn revision(&self) -> [u64; 4] {
        [
            self.stage.revision(),
            self.viewer.revision(),
            self.strip.revision(),
            self.voice.revision(),
        ]
    }
}

/// One surface's places, kept between placements.
#[derive(Debug, Default)]
pub(crate) struct SurfacePlaces {
    videos: CallSlots<TileKey>,
    voices: CallSlots<TileKey>,
    row: CallSlots<Uuid>,
    /// Automatic's reading, since when, and the room and choice it was read for.
    held: Option<Held>,
    placed: Option<Placement>,
    /// Counts the changes to `placed`, so the shell sees one without copying it.
    revision: u64,
}

#[derive(Clone, Copy, Debug)]
struct Held {
    reading: Reading,
    since: Instant,
    room: Room,
    chosen: CallLayout,
}

impl SurfacePlaces {
    /// What was placed last; none before the first placement, or once forgotten.
    pub(crate) fn placed(&self) -> Option<&Placement> {
        self.placed.as_ref()
    }

    /// How many times what was placed changed.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// The surface isn't drawn: nothing is placed (its keepers stay for when it comes back).
    pub(crate) fn forget(&mut self) {
        self.set_placed(None);
    }

    fn set_placed(&mut self, placed: Option<Placement>) {
        if placed != self.placed {
            self.placed = placed;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Places `input` at `now`; returns when the places would change without a new post.
    pub(crate) fn place(
        &mut self,
        input: &Input<'_>,
        talkers: &Talkers,
        now: Instant,
    ) -> Option<Instant> {
        let voices = self.voices_at(talkers, now);
        let (mut counts, voice_due) = counts(input.people, input.received, Some(&voices));
        let (wanted, spotlit, hold_due) = self.wanted_held(input, counts, now);
        // A picture spotlit by hand that earns no tile of its own still takes one.
        if let Some(spotlit) = spotlit
            && !earns(spotlit, input.people, &self.voices_at(talkers, now))
        {
            counts.earners += 1;
            counts.quiet = counts.quiet.saturating_sub(1);
        }
        self.hand_over_spotlight(spotlit, input.people);
        let plan = plan(input.surface, input.room, wanted, counts);
        let mut due = [hold_due, voice_due].into_iter().flatten().min();
        let mut sooner = |at: Option<Instant>| {
            due = [due, at].into_iter().flatten().min();
        };
        let tiles = if plan.everyone {
            everyone_in_order(input.people, talkers)
        } else {
            let (tiles, at) = self.place_tiles(input, &plan, spotlit, talkers, now);
            sooner(at);
            tiles
        };
        let (row, more, at) = self.place_row(input, &plan, spotlit, &tiles, talkers, now);
        sooner(at);
        self.set_placed(Some(Placement {
            surface: input.surface,
            plan,
            spotlit,
            tiles,
            row,
            more,
        }));
        due
    }

    /// The voices to count at `now`, by the places they hold here.
    fn voices_at<'a>(&'a self, talkers: &'a Talkers, now: Instant) -> Voices<'a> {
        Voices {
            talkers,
            now,
            held: &self.voices,
        }
    }

    /// The spotlight changed hands: the picture it left takes the new one's place, nobody else
    /// moving, when both contend in the same places (videos, or voices).
    fn hand_over_spotlight(&mut self, spotlit: Option<TileKey>, people: &[Person]) {
        let before = self.placed.as_ref().and_then(|placed| placed.spotlit);
        let (Some(old), Some(new)) = (before, spotlit) else {
            return;
        };
        if old == new {
            return;
        }
        let video = |tile: TileKey| received(tile, people);
        let voice = |tile: TileKey| {
            tile.kind == VideoKind::Camera
                && people
                    .iter()
                    .any(|person| person.user == tile.user && !person.camera)
        };
        if video(old) && video(new) {
            self.videos.hand_over(new, old);
        } else if voice(old) && voice(new) {
            self.voices.hand_over(new, old);
        }
    }

    /// How the tiles go, which picture is spotlit, and when a held reading would change.
    fn wanted_held(
        &mut self,
        input: &Input<'_>,
        counts: Counts,
        now: Instant,
    ) -> (Wanted, Option<TileKey>, Option<Instant>) {
        let mut due = None;
        let (wanted, spotlit) = wanted(input.chosen, input.pinned, input.featured, || {
            let (read, held_due) = self.held_reading(input, counts, now);
            due = held_due;
            read
        });
        (wanted, spotlit, due)
    }

    /// Automatic's reading of the room, held [`SLOT_SWAP_HOLD`] after it last changed unless
    /// the room or the choice changed; and when a held one would change.
    fn held_reading(
        &mut self,
        input: &Input<'_>,
        counts: Counts,
        now: Instant,
    ) -> (Reading, Option<Instant>) {
        let read = reading(input.surface, input.room, counts);
        let fresh = Held {
            reading: read,
            since: now,
            room: input.room,
            chosen: input.chosen,
        };
        let Some(held) = self.held else {
            self.held = Some(fresh);
            return (read, None);
        };
        let moved = held.room != input.room || held.chosen != input.chosen;
        if held.reading == read || moved || now >= held.since + SLOT_SWAP_HOLD {
            // Same reading: keep its time; else the new one starts now.
            self.held = Some(if held.reading == read {
                Held {
                    since: held.since,
                    ..fresh
                }
            } else {
                fresh
            });
            return (read, None);
        }
        (held.reading, Some(held.since + SLOT_SWAP_HOLD))
    }

    /// The tiles besides the spotlit picture: yours first (your camera is your own preview, your
    /// share a card: neither is received, so neither takes a received video's place), then
    /// others' videos as far as they are received, then voices in the places left.
    fn place_tiles(
        &mut self,
        input: &Input<'_>,
        plan: &Plan,
        spotlit: Option<TileKey>,
        talkers: &Talkers,
        now: Instant,
    ) -> (Vec<TileKey>, Option<Instant>) {
        let received_left = input.received.saturating_sub(usize::from(
            spotlit.is_some_and(|tile| received(tile, input.people)),
        ));
        let (yours, others): (Vec<Contender<TileKey>>, Vec<Contender<TileKey>>) =
            video_contenders(input.people)
                .filter(|contender| Some(contender.key) != spotlit)
                .partition(|contender| contender.yours);
        let mut tiles: Vec<TileKey> = yours
            .iter()
            .map(|contender| contender.key)
            .take(plan.places)
            .collect();
        let video_places = plan.places.saturating_sub(tiles.len()).min(received_left);
        let videos = self.videos.place(&others, video_places, talkers, now);
        tiles.extend(&videos.keys);
        let voices: Vec<Contender<TileKey>> = voice_contenders(input.people)
            .filter(|contender| Some(contender.key) != spotlit)
            .collect();
        let voice_places = plan.places.saturating_sub(tiles.len());
        let voices = self.voices.place(&voices, voice_places, talkers, now);
        tiles.extend(&voices.keys);
        let due = [videos.next_change, voices.next_change]
            .into_iter()
            .flatten()
            .min();
        (tiles, due)
    }

    /// The avatar row: everyone without a tile of their own, as many as fit, and how many fold
    /// into "+n".
    fn place_row(
        &mut self,
        input: &Input<'_>,
        plan: &Plan,
        spotlit: Option<TileKey>,
        tiles: &[TileKey],
        talkers: &Talkers,
        now: Instant,
    ) -> (Vec<Uuid>, usize, Option<Instant>) {
        let Some(row) = plan.row else {
            return (Vec::new(), 0, None);
        };
        let has_tile = |user: Uuid| {
            let camera = TileKey::camera(user);
            tiles.contains(&camera) || spotlit == Some(camera)
        };
        let waiting: Vec<Contender<Uuid>> = input
            .people
            .iter()
            .filter(|person| !has_tile(person.user))
            .map(|person| Contender {
                key: person.user,
                user: person.user,
                kind: SlotKind::Anyone,
                yours: person.you,
            })
            .collect();
        let places = if waiting.len() > row.fits {
            row.fits - 1
        } else {
            waiting.len()
        };
        let kept = self.row.place(&waiting, places, talkers, now);
        let more = waiting.len() - kept.keys.len();
        (kept.keys, more, kept.next_change)
    }
}

/// How the tiles go for `chosen`, and which picture is spotlit: the one `pinned` (by hand, or
/// the newest share's) in any layout, else the `featured` one (the speaker's) where the layout
/// has a spotlight; Automatic's spotlight only while the room reads as one (`read`, asked only
/// for Automatic).
pub(crate) fn wanted(
    chosen: CallLayout,
    pinned: Option<TileKey>,
    featured: Option<TileKey>,
    read: impl FnOnce() -> Reading,
) -> (Wanted, Option<TileKey>) {
    let picture = pinned.or(featured);
    match chosen {
        CallLayout::Alone => (Wanted::Alone, picture),
        CallLayout::Grid => match pinned {
            Some(pinned) => (Wanted::Spotlight(None), Some(pinned)),
            None => (Wanted::Grid, None),
        },
        CallLayout::Beside | CallLayout::Below => {
            let side = if chosen == CallLayout::Beside {
                Arrangement::Beside
            } else {
                Arrangement::Below
            };
            match picture {
                Some(picture) => (Wanted::Spotlight(Some(side)), Some(picture)),
                None => (Wanted::Grid, None),
            }
        }
        CallLayout::Automatic => match (pinned, read(), featured) {
            (Some(pinned), _, _) => (Wanted::Spotlight(None), Some(pinned)),
            (None, Reading::Spotlight, Some(featured)) => (Wanted::Spotlight(None), Some(featured)),
            _ => (Wanted::Grid, None),
        },
    }
}

mod contenders;
mod people;

use contenders::Voices;
pub(crate) use contenders::{counts, received};
pub(crate) use people::{PeoplePlacement, PeoplePlaces};

#[cfg(test)]
#[path = "call_places_tests.rs"]
mod tests;
