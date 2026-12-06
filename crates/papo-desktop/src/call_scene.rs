//! How a call's room is laid out at scale (`docs/design.md` §17.12): one planner for every
//! surface. It reads the room (how many people, who earns a tile, cameras, shares) and the room
//! it has, and says how the tiles go, how many places they have, and whether an avatar row runs
//! under them. Who fills the places is `call_places`' (by the SDK's slot rule), the tiles' look
//! `call_stage`'s.
//!
//! - **Tiles go to video:** a camera or a share earns a tile, someone talking with the camera
//!   off only a spare one; everyone else is an avatar in the row. No tile is shorter than the
//!   surface's smallest.
//! - **Automatic reads the room:** a grid when several cameras fit at the surface's "grid
//!   from" height (never brought here), else the spotlight with people beside it (a wide, short
//!   room) or below it.
//! - **A grid holds everyone** (camera off included) when everyone fits at "grid from" and every
//!   video is received, else the tiles that earn one, as many as fit at the smallest.
//!
//! Pure: counts and rooms in, a plan out. Tiles are planned at 16 : 9; placement then holds the
//! plan to what each tile's own shape draws (`call_fit`).

use crate::call_arrangement::Arrangement;
use crate::call_layout::Room;
use crate::design::{
    AVATAR_ROW_GAP_PT, BELOW_ROW_SHARE, PLANNED_ASPECT, SCALE_HERE, SCALE_STAGE, SCALE_TALL,
    SCALE_VIEWER, ScaleMeasures, TILE_GAP_PT, VOICE_ROOM_CELL_PT,
};

/// Where a call is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Surface {
    /// Show the call here.
    Here,
    /// The call channel's stage, compact.
    Stage,
    /// The call channel's stage, tall: dragged taller, or Hide chat.
    Tall,
    /// The call viewer.
    Viewer,
}

impl Surface {
    /// The call channel's stage by its shape (Christian, 2026-12-06): tall while its room is
    /// less than twice as wide as tall, the same test as people beside or below.
    pub(crate) fn of_channel(room: Room) -> Surface {
        if room.width_pt >= WIDE_ROOM * room.height_pt {
            Surface::Stage
        } else {
            Surface::Tall
        }
    }

    /// Its measures.
    pub(crate) fn measures(self) -> ScaleMeasures {
        match self {
            Surface::Here => SCALE_HERE,
            Surface::Stage => SCALE_STAGE,
            Surface::Tall => SCALE_TALL,
            Surface::Viewer => SCALE_VIEWER,
        }
    }
}

/// A room at least this many times as wide as it is tall is wide: people beside.
const WIDE_ROOM: f32 = 2.0;

/// The room's people, counted for the plan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    /// Every tile if everyone were one: each person's, then each share.
    pub(crate) everyone: usize,
    /// The tiles that earn a place (cameras, shares, talkers with the camera off), the spotlit
    /// picture among them, as many as can be shown (received videos are capped).
    pub(crate) earners: usize,
    /// The people who earn no tile of their own: the avatar row's.
    pub(crate) quiet: usize,
    /// Others' cameras on.
    pub(crate) cameras: usize,
    /// A share is on.
    pub(crate) share: bool,
    /// Others' videos are more than the call receives: some of them can't be tiles, so the grid
    /// never holds everyone.
    pub(crate) capped: bool,
}

/// What Automatic makes of the room; held by the shell so it never flips between words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    Grid,
    Spotlight,
}

/// Automatic's reading of `counts` in `room` on `surface`: a grid when there is no share,
/// several others' cameras, and the tiles that earn one fit at the surface's grid height over
/// an avatar row; else the spotlight. Brought here, always the spotlight.
pub(crate) fn reading(surface: Surface, room: Room, counts: Counts) -> Reading {
    let measures = surface.measures();
    let Some(grid_from_pt) = measures.grid_from_pt else {
        return Reading::Spotlight;
    };
    if counts.share || counts.cameras <= 1 {
        return Reading::Spotlight;
    }
    let over_row = Room {
        width_pt: room.width_pt,
        height_pt: room.height_pt - measures.avatar_band_pt - TILE_GAP_PT,
    };
    if planned_height(counts.earners, over_row) >= grid_from_pt {
        Reading::Grid
    } else {
        Reading::Spotlight
    }
}

/// How the tiles go, as wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    Grid,
    /// A spotlit picture, people beside or below it (`None`: by the room's shape).
    Spotlight(Option<Arrangement>),
    /// The viewer's picture alone.
    Alone,
}

/// The plan for a room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plan {
    pub(crate) arrangement: Arrangement,
    /// The grid holds everyone, camera off included: nobody is in the avatar row.
    pub(crate) everyone: bool,
    /// Places for tiles besides the spotlit picture.
    pub(crate) places: usize,
    /// The tiles' room: the whole room, less the avatar row's band and a gap.
    pub(crate) tiles: Room,
    /// The row under a spotlit picture, or the column beside it: its height or width.
    pub(crate) side_pt: f32,
    /// The avatar row, while anyone goes there.
    pub(crate) row: Option<RowPlan>,
}

/// The avatar row under the tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RowPlan {
    pub(crate) avatar_pt: f32,
    pub(crate) band_pt: f32,
    /// How many avatars fit side by side ("+n" takes the last one past that).
    pub(crate) fits: usize,
}

/// The plan for `counts` in `room` on `surface`, laid out as `wanted`.
pub(crate) fn plan(surface: Surface, room: Room, wanted: Wanted, counts: Counts) -> Plan {
    match wanted {
        Wanted::Grid => grid(surface, room, counts),
        Wanted::Spotlight(side) => spotlight(surface, room, side, counts),
        Wanted::Alone => Plan {
            arrangement: Arrangement::Alone,
            everyone: false,
            places: 0,
            tiles: room,
            side_pt: 0.0,
            row: None,
        },
    }
}

/// The grid: everyone while they fit at the grid height (the smallest tile where a surface
/// never tiles by itself), else the tiles that earn one, as many as fit at the smallest, and
/// the avatar row.
fn grid(surface: Surface, room: Room, counts: Counts) -> Plan {
    let measures = surface.measures();
    let everyone_from = measures.grid_from_pt.unwrap_or(measures.smallest_pt);
    let all = Plan {
        arrangement: Arrangement::Grid,
        everyone: true,
        places: counts.everyone,
        tiles: room,
        side_pt: 0.0,
        row: None,
    };
    let everyone_fits = !counts.capped;
    if everyone_fits && planned_height(counts.everyone, room) >= everyone_from {
        return all;
    }
    let tiles = over_row(room, measures);
    let mut places = counts.earners;
    while places > 1 && planned_height(places, tiles) < measures.smallest_pt {
        places -= 1;
    }
    if everyone_fits && places >= counts.everyone {
        return all;
    }
    Plan {
        arrangement: Arrangement::Grid,
        everyone: false,
        places,
        tiles,
        side_pt: 0.0,
        row: Some(row_plan(room.width_pt, measures)),
    }
}

/// The spotlight: the picture, and beside or below it as many of the other tiles that earn one
/// as fit; an avatar row under them while anyone earns none, or not every earner fits.
fn spotlight(surface: Surface, room: Room, side: Option<Arrangement>, counts: Counts) -> Plan {
    let measures = surface.measures();
    let others = counts.earners.saturating_sub(1);
    let arranged = |tiles: Room| {
        let arrangement = match side {
            Some(Arrangement::Beside) => Arrangement::Beside,
            Some(Arrangement::Below) => Arrangement::Below,
            _ if tiles.width_pt >= WIDE_ROOM * tiles.height_pt => Arrangement::Beside,
            _ => Arrangement::Below,
        };
        let (fits, side_pt) = side_fits(arrangement, tiles, measures);
        (arrangement, if others == 0 { 0 } else { fits }, side_pt)
    };
    let mut with_row = counts.quiet > 0;
    let mut tiles = if with_row {
        over_row(room, measures)
    } else {
        room
    };
    let (mut arrangement, mut fits, mut side_pt) = arranged(tiles);
    if !with_row && others > fits {
        with_row = true;
        tiles = over_row(room, measures);
        (arrangement, fits, side_pt) = arranged(tiles);
    }
    Plan {
        arrangement,
        everyone: false,
        places: others.min(fits),
        tiles,
        side_pt,
        row: with_row.then(|| row_plan(room.width_pt, measures)),
    }
}

/// How many 16 : 9 tiles fit beside a spotlit picture in `tiles` (a column), or below it (a
/// row a fifth of the room tall, between the smallest tile and its largest), and the column's
/// width or the row's height.
fn side_fits(arrangement: Arrangement, tiles: Room, measures: ScaleMeasures) -> (usize, f32) {
    if arrangement == Arrangement::Beside {
        let tile_pt = measures.column_pt / PLANNED_ASPECT;
        let fits = whole((tiles.height_pt + TILE_GAP_PT) / (tile_pt + TILE_GAP_PT));
        return (fits, measures.column_pt);
    }
    let row_pt = (tiles.height_pt * BELOW_ROW_SHARE)
        .clamp(measures.smallest_pt, measures.below_row_max_pt)
        .floor();
    let tile_pt = row_pt * PLANNED_ASPECT;
    let fits = whole((tiles.width_pt + TILE_GAP_PT) / (tile_pt + TILE_GAP_PT));
    (fits, row_pt)
}

/// The avatar row across `width_pt`: how many avatars fit.
fn row_plan(width_pt: f32, measures: ScaleMeasures) -> RowPlan {
    RowPlan {
        avatar_pt: measures.avatar_pt,
        band_pt: measures.avatar_band_pt,
        fits: whole((width_pt + AVATAR_ROW_GAP_PT) / (measures.avatar_pt + AVATAR_ROW_GAP_PT))
            .max(1),
    }
}

/// `room` less the avatar row's band and the gap above it.
fn over_row(room: Room, measures: ScaleMeasures) -> Room {
    Room {
        width_pt: room.width_pt,
        height_pt: (room.height_pt - measures.avatar_band_pt - TILE_GAP_PT).max(0.0),
    }
}

/// How many avatars the room of avatars (a voice call's grown stage, §17.12) holds in `room`:
/// its cells' columns and rows, at least one of each.
pub(crate) fn voice_room_fits(room: Room) -> [usize; 2] {
    let cell = VOICE_ROOM_CELL_PT + TILE_GAP_PT;
    [
        whole((room.width_pt + TILE_GAP_PT) / cell).max(1),
        whole((room.height_pt + TILE_GAP_PT) / cell).max(1),
    ]
}

/// How tall `count` 16 : 9 tiles are in `room` in their best grid (as the mock plans them).
pub(crate) fn planned_height(count: usize, room: Room) -> f32 {
    let mut best: f32 = 0.0;
    for columns in 1..=count.max(1) {
        let rows = count.max(1).div_ceil(columns);
        let width = (room.width_pt - gaps(columns)) / count_f32(columns);
        let height = (room.height_pt - gaps(rows)) / count_f32(rows);
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        best = best.max(height.min(width / PLANNED_ASPECT));
    }
    best
}

/// The gaps between `count` tiles in a line.
fn gaps(count: usize) -> f32 {
    count_f32(count.saturating_sub(1)) * TILE_GAP_PT
}

#[expect(clippy::cast_precision_loss, reason = "a few dozen tiles")]
fn count_f32(count: usize) -> f32 {
    count as f32
}

/// The whole number of `value`, never negative.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a small count of whole tiles, floored at none"
)]
fn whole(value: f32) -> usize {
    value.floor().max(0.0) as usize
}

#[cfg(test)]
#[path = "call_scene_tests.rs"]
mod tests;
