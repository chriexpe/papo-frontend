//! Who is where on a surface of the client's call (`docs/design.md` §17.12): the plan for its
//! room (`call_scene`), filled by the SDK's slot rule (`CallSlots`), kept between placements so
//! nobody moves but by the rule. One per surface: the stage (its channel's, or brought here;
//! never both) and the call viewer.
//!
//! - **Video tiles** (cameras and shares) are at most as many as the call receives at once (the
//!   engine's receive slots), the spotlit picture among them; yours cost nothing (your camera is
//!   your own preview, your share a card). Voices (talking with the camera off) take the places
//!   left.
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

/// One surface's places, kept between placements.
#[derive(Debug, Default)]
pub(crate) struct SurfacePlaces {
    videos: CallSlots<TileKey>,
    voices: CallSlots<TileKey>,
    row: CallSlots<Uuid>,
    /// Automatic's reading, since when, and the room and choice it was read for.
    held: Option<Held>,
    placed: Option<Placement>,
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

    /// The surface isn't drawn: nothing is placed (its keepers stay for when it comes back).
    pub(crate) fn forget(&mut self) {
        self.placed = None;
    }

    /// Places `input` at `now`; returns when the places would change without a new post.
    pub(crate) fn place(
        &mut self,
        input: &Input<'_>,
        talkers: &Talkers,
        now: Instant,
    ) -> Option<Instant> {
        let counts = counts(input);
        let (wanted, spotlit, hold_due) = self.wanted(input, counts, now);
        let plan = plan(input.surface, input.room, wanted, counts);
        let mut due = hold_due;
        let mut sooner = |at: Option<Instant>| {
            due = match (due, at) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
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
        self.placed = Some(Placement {
            surface: input.surface,
            plan,
            spotlit,
            tiles,
            row,
            more,
        });
        due
    }

    /// How the tiles go, which picture is spotlit, and when a held reading would change.
    fn wanted(
        &mut self,
        input: &Input<'_>,
        counts: Counts,
        now: Instant,
    ) -> (Wanted, Option<TileKey>, Option<Instant>) {
        let picture = input.pinned.or(input.featured);
        match input.chosen {
            CallLayout::Alone => return (Wanted::Alone, picture, None),
            CallLayout::Grid => {
                return match input.pinned {
                    Some(pinned) => (Wanted::Spotlight(None), Some(pinned), None),
                    None => (Wanted::Grid, None, None),
                };
            }
            CallLayout::Beside | CallLayout::Below => {
                let side = if input.chosen == CallLayout::Beside {
                    Arrangement::Beside
                } else {
                    Arrangement::Below
                };
                return match picture {
                    Some(picture) => (Wanted::Spotlight(Some(side)), Some(picture), None),
                    None => (Wanted::Grid, None, None),
                };
            }
            CallLayout::Automatic => {}
        }
        let (read, due) = self.held_reading(input, counts, now);
        match (input.pinned, read, input.featured) {
            (Some(pinned), _, _) => (Wanted::Spotlight(None), Some(pinned), due),
            (None, Reading::Spotlight, Some(featured)) => {
                (Wanted::Spotlight(None), Some(featured), due)
            }
            _ => (Wanted::Grid, None, due),
        }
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

    /// The tiles besides the spotlit picture: videos first, as many as are received, then
    /// voices in the places left.
    fn place_tiles(
        &mut self,
        input: &Input<'_>,
        plan: &Plan,
        spotlit: Option<TileKey>,
        talkers: &Talkers,
        now: Instant,
    ) -> (Vec<TileKey>, Option<Instant>) {
        let received_left = input.received.saturating_sub(usize::from(
            spotlit.is_some_and(|tile| costs(tile, input.people)),
        ));
        let videos: Vec<Contender<TileKey>> = video_contenders(input.people)
            .filter(|contender| Some(contender.key) != spotlit)
            .collect();
        let yours = videos.iter().filter(|contender| contender.yours).count();
        let video_places = plan.places.min(received_left + yours);
        let videos = self.videos.place(&videos, video_places, talkers, now);
        let voices: Vec<Contender<TileKey>> = input
            .people
            .iter()
            .filter(|person| !person.camera)
            .map(|person| Contender {
                key: TileKey::camera(person.user),
                user: person.user,
                kind: SlotKind::Voice,
                yours: person.you,
            })
            .filter(|contender| Some(contender.key) != spotlit)
            .collect();
        let voice_places = plan.places.saturating_sub(videos.keys.len());
        let voices = self.voices.place(&voices, voice_places, talkers, now);
        let due = [videos.next_change, voices.next_change]
            .into_iter()
            .flatten()
            .min();
        let mut tiles = videos.keys;
        tiles.extend(voices.keys);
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

/// The room counted for the plan: others' videos as far as they are received (shares first),
/// yours always.
fn counts(input: &Input<'_>) -> Counts {
    let people = input.people;
    let count =
        |each: &dyn Fn(&Person) -> bool| people.iter().filter(|person| each(person)).count();
    let others_shares = count(&|person| !person.you && person.sharing);
    let others_cameras = count(&|person| !person.you && person.camera);
    let received_shares = others_shares.min(input.received);
    let received_cameras = others_cameras.min(input.received - received_shares);
    let your_camera = count(&|person| person.you && person.camera);
    let your_share = count(&|person| person.you && person.sharing);
    let talkers = count(&|person| !person.camera && person.talking);
    Counts {
        everyone: people.len() + others_shares + your_share,
        earners: received_shares + received_cameras + your_camera + your_share + talkers,
        quiet: people.len() - received_cameras - your_camera - talkers,
        cameras: others_cameras,
        share: others_shares + your_share > 0,
    }
}

/// Everyone's tiles, people in the order they arrived, each share after its person's tile.
fn everyone_in_order(people: &[Person], talkers: &Talkers) -> Vec<TileKey> {
    let mut ordered: Vec<&Person> = people.iter().collect();
    ordered.sort_by_key(|person| talkers.arrival(person.user).unwrap_or(usize::MAX));
    ordered
        .into_iter()
        .flat_map(|person| {
            let share = person.sharing.then(|| TileKey::screen(person.user));
            std::iter::once(TileKey::camera(person.user)).chain(share)
        })
        .collect()
}

/// The videos that contend for a tile: shares, then cameras on.
fn video_contenders(people: &[Person]) -> impl Iterator<Item = Contender<TileKey>> + '_ {
    people.iter().flat_map(|person| {
        let share = person.sharing.then(|| Contender {
            key: TileKey::screen(person.user),
            user: person.user,
            kind: SlotKind::Share,
            yours: person.you,
        });
        let camera = person.camera.then(|| Contender {
            key: TileKey::camera(person.user),
            user: person.user,
            kind: SlotKind::Camera,
            yours: person.you,
        });
        share.into_iter().chain(camera)
    })
}

/// Whether `tile` is a video the call receives (someone else's camera or share).
fn costs(tile: TileKey, people: &[Person]) -> bool {
    people.iter().any(|person| {
        person.user == tile.user
            && !person.you
            && match tile.kind {
                VideoKind::Screen => person.sharing,
                VideoKind::Camera => person.camera,
            }
    })
}

mod people;

pub(crate) use people::{PeoplePlacement, PeoplePlaces};

#[cfg(test)]
#[path = "call_places_tests.rs"]
mod tests;
