//! A surface's tiles held to its smallest by their real shapes (`docs/design.md` §17.12): the
//! planner counts tiles at 16 : 9, but each is drawn at its picture's shape (`call_fit`), so
//! what it planned is checked against what would be drawn before anything is placed.
//!
//! - **Too wide for the column:** a picture whose shape alone makes it shorter than the
//!   surface's smallest in the column beside a spotlight (a 21 : 9 camera in the 128 pt column)
//!   never takes a place there, however tall the stage grows: it waits in the avatar row, and so
//!   isn't received. It still can in a grid, in a row below, or spotlit.
//! - **Too many together:** tiles that share a column, a row or a grid can make one another too
//!   short (rows share one height); then one place fewer, until they fit. A grid of everyone that
//!   doesn't hold at its height is no grid of everyone.
//!
//! The search runs on copies of the slot keepers and keeps only the placement that fits, so a
//! placement is the same for the same room, people and shapes: nobody is added and dropped
//! again on every poll, and the slot rule's hold is untouched. A shape is the picture's, else
//! the one it last showed in this call (`CallVideos::tile_shape`), so taking a camera's video
//! away (and with it its picture) doesn't bring it back.

use std::time::Instant;

use papo_sdk_ui::{Contender, Talkers};

use super::contenders::{everyone_in_order, received, video_contenders, voice_contenders};
use super::{Input, SurfacePlaces};
use crate::call_fit::{band_holds, fitted};
use crate::call_layout::Room;
use crate::call_scene::{Counts, Plan, Surface, Wanted, plan as plan_for};
use crate::call_spotlight::TileKey;

impl SurfacePlaces {
    /// The plan for `counts` laid out as `wanted`, and its tiles besides `spotlit`, each at least
    /// the surface's smallest as drawn; and when the tiles' places next change by themselves.
    pub(super) fn fit_tiles(
        &mut self,
        input: &Input<'_>,
        mut counts: Counts,
        wanted: Wanted,
        spotlit: Option<TileKey>,
        talkers: &Talkers,
        now: Instant,
    ) -> (Plan, Vec<TileKey>, Option<Instant>) {
        let measures = input.surface.measures();
        let spotlit_shape = spotlit.map(|tile| (input.shape_of)(tile));
        let contenders: Vec<Contender<TileKey>> = video_contenders(input.people)
            .filter(|contender| Some(contender.key) != spotlit)
            .collect();
        let videos: Vec<TileKey> = contenders.iter().map(|contender| contender.key).collect();
        let shapes: Vec<VideoShape> = contenders
            .iter()
            .map(|contender| VideoShape {
                shape: (input.shape_of)(contender.key),
                yours: contender.yours,
            })
            .collect();
        let received_left = input.received.saturating_sub(usize::from(
            spotlit.is_some_and(|tile| received(tile, input.people)),
        ));
        let (mut plan, fewer, holds) = without_too_wide(
            input.surface,
            input.room,
            wanted,
            counts,
            &shapes,
            received_left,
        );
        counts = fewer;
        let too_wide: Vec<TileKey> = videos
            .iter()
            .zip(holds)
            .filter(|(_, holds)| !holds)
            .map(|(&tile, _)| tile)
            .collect();
        let kept = (self.videos.clone(), self.voices.clone());
        // Each try takes a place away, so this ends; the bound only guards it.
        for _ in 0..=input.people.len() * 2 {
            (self.videos, self.voices) = (kept.0.clone(), kept.1.clone());
            let (tiles, due) = if plan.everyone {
                (everyone_in_order(input.people, talkers), None)
            } else {
                self.place_tiles(input, &plan, spotlit, &too_wide, talkers, now)
            };
            let shapes: Vec<f32> = tiles.iter().map(|&tile| (input.shape_of)(tile)).collect();
            let least_pt = if plan.everyone {
                measures.grid_from_pt.unwrap_or(measures.smallest_pt)
            } else {
                measures.smallest_pt
            };
            if tiles.is_empty() || fitted(&plan, spotlit_shape, &shapes).others_fit(least_pt) {
                return (plan, tiles, due);
            }
            if plan.everyone {
                counts.capped = true;
            } else {
                // One place fewer than were just drawn.
                let earners = tiles.len() + usize::from(spotlit.is_some()) - 1;
                counts.quiet += counts.earners.saturating_sub(earners);
                counts.earners = earners;
            }
            plan = plan_for(input.surface, input.room, wanted, counts);
        }
        (self.videos, self.voices) = kept;
        (plan, Vec::new(), None)
    }
}

/// A video that may take a tile besides the spotlit picture: its shape, and whether it is yours
/// (never received, so never counted against the receive cap).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct VideoShape {
    pub(crate) shape: f32,
    pub(crate) yours: bool,
}

/// The plan for `counts` in `room` on `surface`, laid out as `wanted`, with the `videos` too wide
/// for its column left out of the earners; the counts it was made for, and which of `videos`
/// can take a place. Of others' videos only `received_left` were counted (the receive cap,
/// less a spotlit one), so leaving out one past the cap counts nobody out.
pub(crate) fn without_too_wide(
    surface: Surface,
    room: Room,
    wanted: Wanted,
    mut counts: Counts,
    videos: &[VideoShape],
    received_left: usize,
) -> (Plan, Counts, Vec<bool>) {
    let smallest_pt = surface.measures().smallest_pt;
    let plan = plan_for(surface, room, wanted, counts);
    let holds: Vec<bool> = videos
        .iter()
        .map(|video| band_holds(&plan, video.shape, smallest_pt))
        .collect();
    let too_wide = |yours: bool| {
        videos
            .iter()
            .zip(&holds)
            .filter(|(video, holds)| video.yours == yours && !**holds)
            .count()
    };
    let others = videos.iter().filter(|video| !video.yours).count();
    let counted_before = others.min(received_left);
    let counted_after = (others - too_wide(false)).min(received_left);
    let left_out = counted_before - counted_after + too_wide(true);
    if left_out == 0 {
        return (plan, counts, holds);
    }
    counts.earners = counts.earners.saturating_sub(left_out);
    counts.quiet += left_out;
    (plan_for(surface, room, wanted, counts), counts, holds)
}

impl SurfacePlaces {
    /// The tiles besides the spotlit picture, none of `left_out`: yours first (your camera is
    /// your own preview, your share a card: neither is received, so neither takes a received
    /// video's place), then others' videos as far as they are received, then voices in the
    /// places left.
    fn place_tiles(
        &mut self,
        input: &Input<'_>,
        plan: &Plan,
        spotlit: Option<TileKey>,
        left_out: &[TileKey],
        talkers: &Talkers,
        now: Instant,
    ) -> (Vec<TileKey>, Option<Instant>) {
        let received_left = input.received.saturating_sub(usize::from(
            spotlit.is_some_and(|tile| received(tile, input.people)),
        ));
        let placeable = |contender: &Contender<TileKey>| {
            Some(contender.key) != spotlit && !left_out.contains(&contender.key)
        };
        let (yours, others): (Vec<Contender<TileKey>>, Vec<Contender<TileKey>>) =
            video_contenders(input.people)
                .filter(placeable)
                .partition(|contender| contender.yours);
        let mut tiles: Vec<TileKey> = yours
            .iter()
            .map(|contender| contender.key)
            .take(plan.places)
            .collect();
        let video_places = plan.places.saturating_sub(tiles.len()).min(received_left);
        let videos = self.videos.place(&others, video_places, talkers, now);
        tiles.extend(&videos.keys);
        let voices: Vec<Contender<TileKey>> =
            voice_contenders(input.people).filter(placeable).collect();
        let voice_places = plan.places.saturating_sub(tiles.len());
        let voices = self.voices.place(&voices, voice_places, talkers, now);
        tiles.extend(&voices.keys);
        let due = [videos.next_change, voices.next_change]
            .into_iter()
            .flatten()
            .min();
        (tiles, due)
    }
}
