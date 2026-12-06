//! How a call's tiles are arranged in a room (`docs/design.md` §17.2, §17.4, §17.7; Christian,
//! 2026-12-01: every surface offers every layout, and Automatic makes each one work at what it
//! can best offer: compact on the stage and Show the call here, more relaxed when the stage is
//! extended, the most in full screen).
//!
//! - Grid: everyone in rows; a tile spotlit by hand still takes the stage, arranged as
//!   Automatic (the caller passes no share's spotlight with it).
//! - Spotlight, people beside: the spotlit picture, everyone else in a column at its right.
//! - Spotlight, people below: the spotlit picture, everyone else in a row under it.
//! - Picture alone (the call viewer's): the picture, the person talking in its corner.
//! - Automatic: beside on a wide, short room (twice as wide as tall or more: the compact stage),
//!   below on a taller one (extended, full screen).
//!
//! Owns the choice and its rule; the tiles are `call_stage`'s, the choice's storage
//! `call_layouts`'.

use crate::call_layout::{NO_PICTURE_ASPECT, Room, layout};
use crate::design::{
    MIN_GRID_TILE_PT, MIN_SIDE_TILE_PT, MIN_SPOTLIT_PT, SPOTLIGHT_COLUMN_PT, SPOTLIGHT_ROW_MAX_PT,
    SPOTLIGHT_ROW_SHARE, TILE_GAP_PT,
};

/// The layout a person chose for a surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CallLayout {
    /// Beside or below, whichever suits the room.
    #[default]
    Automatic,
    Grid,
    Beside,
    Below,
    /// The call viewer's picture alone, the talker in its corner.
    Alone,
}

impl CallLayout {
    /// How it is saved.
    pub(crate) fn name(self) -> &'static str {
        match self {
            CallLayout::Automatic => "automatic",
            CallLayout::Grid => "grid",
            CallLayout::Beside => "beside",
            CallLayout::Below => "below",
            CallLayout::Alone => "alone",
        }
    }

    /// The layout saved as `name`; anything else is Automatic.
    pub(crate) fn named(name: &str) -> CallLayout {
        match name {
            "grid" => CallLayout::Grid,
            "beside" => CallLayout::Beside,
            "below" => CallLayout::Below,
            "alone" => CallLayout::Alone,
            _ => CallLayout::Automatic,
        }
    }
}

/// How the tiles go, once the choice met the room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arrangement {
    Grid,
    Beside,
    Below,
    Alone,
}

/// The arrangement for `layout` in `room`, with a picture of `aspect` spotlit (`None`: nobody
/// is, so the grid) and `others` other tiles beside it.
pub(crate) fn arrange(
    layout: CallLayout,
    spotlit: Option<f32>,
    others: usize,
    room: Room,
) -> Arrangement {
    if spotlit.is_none() {
        return Arrangement::Grid;
    }
    match layout {
        CallLayout::Beside => Arrangement::Beside,
        CallLayout::Below => Arrangement::Below,
        CallLayout::Alone => Arrangement::Alone,
        CallLayout::Automatic | CallLayout::Grid => automatic(others, room),
    }
}

/// Automatic's arrangement: a wide, short room (the compact stage) keeps its height for the
/// picture, people beside; a taller one (extended, full screen) has the height for a row.
fn automatic(others: usize, room: Room) -> Arrangement {
    if others == 0 || room.width_pt >= WIDE_ROOM * room.height_pt {
        Arrangement::Beside
    } else {
        Arrangement::Below
    }
}

/// A room at least this many times as wide as it is tall puts people beside (Automatic).
const WIDE_ROOM: f32 = 2.0;

/// The spotlit picture's room with the column at its right.
pub(crate) fn beside_room(room: Room) -> Room {
    Room {
        width_pt: room.width_pt - SPOTLIGHT_COLUMN_PT - TILE_GAP_PT,
        height_pt: room.height_pt,
    }
}

/// The spotlit picture's room with the row under it, and the row's own room.
pub(crate) fn below_room(room: Room) -> (Room, Room) {
    let row_pt = (room.height_pt * SPOTLIGHT_ROW_SHARE)
        .min(SPOTLIGHT_ROW_MAX_PT)
        .floor();
    (
        Room {
            width_pt: room.width_pt,
            height_pt: room.height_pt - row_pt - TILE_GAP_PT,
        },
        Room {
            width_pt: room.width_pt,
            height_pt: row_pt,
        },
    )
}

/// How far a stage grows by itself (Christian, 2026-12-02): the least height from `from_pt` up
/// to `to_pt`, in 8 pt steps, at which every tile of `aspects` arranged by `chosen` (the
/// `spotlit` one spotlit) is at least the minimum tall; `to_pt` when none is. `room_of` maps a
/// stage height to its tiles' room.
pub(crate) fn grown_height(
    aspects: &[f32],
    spotlit: Option<usize>,
    chosen: CallLayout,
    [from_pt, to_pt]: [f32; 2],
    room_of: impl Fn(f32) -> Room,
) -> f32 {
    const STEP_PT: f32 = 8.0;
    let mut height_pt = from_pt;
    while height_pt < to_pt {
        if tiles_usable(aspects, spotlit, chosen, room_of(height_pt)) {
            return height_pt;
        }
        height_pt += STEP_PT;
    }
    to_pt.max(from_pt)
}

/// Whether every tile is at least the minimum tall in `room`.
fn tiles_usable(aspects: &[f32], spotlit: Option<usize>, chosen: CallLayout, room: Room) -> bool {
    let others: Vec<f32> = aspects
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != spotlit)
        .map(|(_, aspect)| *aspect)
        .collect();
    let spotlit_aspect = spotlit.and_then(|index| aspects.get(index).copied());
    match arrange(chosen, spotlit_aspect, others.len(), room) {
        Arrangement::Grid => layout(aspects, room).height_pt >= MIN_GRID_TILE_PT,
        Arrangement::Alone => true,
        Arrangement::Beside => {
            let column = Room {
                width_pt: SPOTLIGHT_COLUMN_PT,
                height_pt: room.height_pt,
            };
            let main = if others.is_empty() {
                room
            } else {
                beside_room(room)
            };
            spotlit_usable(spotlit_aspect, main)
                && (others.is_empty() || layout(&others, column).height_pt >= MIN_SIDE_TILE_PT)
        }
        Arrangement::Below if others.is_empty() => spotlit_usable(spotlit_aspect, room),
        Arrangement::Below => {
            let (main, row) = below_room(room);
            spotlit_usable(spotlit_aspect, main)
                && layout(&others, row).height_pt >= MIN_SIDE_TILE_PT
        }
    }
}

/// Minimum tile height for non-spotlit tiles in a spotlight column or row before overflowing
/// excess tiles into a "+n" summary tile so controls and avatars stay legible.
pub(crate) const MIN_OTHER_TILE_PT: f32 = 48.0;

/// How many of `other_aspects` fit visibly in a spotlight side column or bottom row (`room`)
/// before overflowing the remainder into a "+n" summary tile. Shared between rendering
/// (`call_stage::tiles`) and video subscription interest (`shell::call_videos`).
pub(crate) fn visible_others_count(other_aspects: &[f32], room: Room) -> usize {
    if other_aspects.len() <= 1 || room.width_pt <= 0.0 || room.height_pt <= 0.0 {
        return other_aspects.len();
    }
    if layout(other_aspects, room).height_pt >= MIN_OTHER_TILE_PT {
        return other_aspects.len();
    }
    // Leave the last slot for the "+n" overflow tile (square aspect).
    for count in (1..other_aspects.len()).rev() {
        let mut aspects = Vec::with_capacity(count + 1);
        aspects.extend_from_slice(&other_aspects[..count]);
        aspects.push(NO_PICTURE_ASPECT);
        if layout(&aspects, room).height_pt >= MIN_OTHER_TILE_PT {
            return count;
        }
    }
    1
}

/// Which indices of `aspects` are visibly drawn (excluding tiles collapsed into a spotlight "+n"
/// overflow badge) when arranged by `chosen` with `spotlit` in `room`.
pub(crate) fn visible_tile_indices(
    aspects: &[f32],
    spotlit: Option<usize>,
    chosen: CallLayout,
    room: Room,
) -> Vec<usize> {
    let spotlit_aspect = spotlit.and_then(|index| aspects.get(index).copied());
    let others: Vec<(usize, f32)> = aspects
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != spotlit)
        .map(|(index, &aspect)| (index, aspect))
        .collect();
    match arrange(chosen, spotlit_aspect, others.len(), room) {
        Arrangement::Grid => (0..aspects.len()).collect(),
        Arrangement::Alone => spotlit.into_iter().collect(),
        Arrangement::Beside => {
            let column_room = Room {
                width_pt: SPOTLIGHT_COLUMN_PT,
                height_pt: room.height_pt,
            };
            let other_aspects: Vec<f32> = others.iter().map(|&(_, a)| a).collect();
            let keep = visible_others_count(&other_aspects, column_room);
            let mut shown: Vec<usize> = spotlit.into_iter().collect();
            shown.extend(others.iter().take(keep).map(|&(i, _)| i));
            shown
        }
        Arrangement::Below => {
            let (_, row_room) = below_room(room);
            let other_aspects: Vec<f32> = others.iter().map(|&(_, a)| a).collect();
            let keep = visible_others_count(&other_aspects, row_room);
            let mut shown: Vec<usize> = spotlit.into_iter().collect();
            shown.extend(others.iter().take(keep).map(|&(i, _)| i));
            shown
        }
    }
}

/// Whether the spotlit picture, of `aspect`, fits `room` at least the minimum tall (or as wide
/// as the room allows, for a picture too wide to be that tall).
fn spotlit_usable(aspect: Option<f32>, room: Room) -> bool {
    let Some(aspect) = aspect else {
        return true;
    };
    let fitted_pt = room.height_pt.min(room.width_pt / aspect);
    fitted_pt >= MIN_SPOTLIT_PT.min(room.width_pt / aspect)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: f32 = 16.0 / 9.0;

    #[test]
    fn nobody_spotlit_is_the_grid_whatever_the_choice() {
        let room = Room {
            width_pt: 900.0,
            height_pt: 300.0,
        };
        for layout in [CallLayout::Automatic, CallLayout::Beside, CallLayout::Below] {
            assert_eq!(arrange(layout, None, 3, room), Arrangement::Grid);
        }
    }

    #[test]
    fn automatic_puts_people_beside_on_a_short_stage_and_below_in_full_screen() {
        let compact = Room {
            width_pt: 1200.0,
            height_pt: 300.0,
        };
        assert_eq!(
            arrange(CallLayout::Automatic, Some(WIDE), 4, compact),
            Arrangement::Beside
        );
        let full_screen = Room {
            width_pt: 1500.0,
            height_pt: 900.0,
        };
        assert_eq!(
            arrange(CallLayout::Automatic, Some(WIDE), 4, full_screen),
            Arrangement::Below
        );
    }

    #[test]
    fn a_chosen_layout_is_kept_and_its_name_reads_back() {
        let room = Room {
            width_pt: 1200.0,
            height_pt: 300.0,
        };
        assert_eq!(
            arrange(CallLayout::Below, Some(WIDE), 4, room),
            Arrangement::Below
        );
        for layout in [
            CallLayout::Automatic,
            CallLayout::Grid,
            CallLayout::Beside,
            CallLayout::Below,
            CallLayout::Alone,
        ] {
            assert_eq!(CallLayout::named(layout.name()), layout);
        }
        assert_eq!(CallLayout::named("sideways"), CallLayout::Automatic);
    }

    #[test]
    fn the_grid_gives_way_to_a_tile_spotlit_by_hand() {
        let room = Room {
            width_pt: 1200.0,
            height_pt: 300.0,
        };
        assert_eq!(arrange(CallLayout::Grid, None, 4, room), Arrangement::Grid);
        assert_eq!(
            arrange(CallLayout::Grid, Some(WIDE), 4, room),
            Arrangement::Beside
        );
    }

    #[test]
    fn a_stage_grows_only_as_far_as_its_tiles_need() {
        let room_of = |height_pt: f32| Room {
            width_pt: 900.0,
            height_pt,
        };
        let four = [WIDE; 4];
        assert_eq!(
            grown_height(&four, None, CallLayout::Automatic, [300.0, 500.0], room_of),
            300.0,
            "four fit as they are"
        );
        let twelve = [WIDE; 12];
        let grown = grown_height(
            &twelve,
            Some(0),
            CallLayout::Beside,
            [300.0, 900.0],
            room_of,
        );
        assert!(grown > 300.0 && grown < 900.0, "{grown}");
        assert!(tiles_usable(
            &twelve,
            Some(0),
            CallLayout::Beside,
            room_of(grown)
        ));
        assert_eq!(
            grown_height(
                &[WIDE; 40],
                Some(0),
                CallLayout::Beside,
                [300.0, 500.0],
                room_of
            ),
            500.0,
            "at most the cap"
        );
    }

    #[test]
    fn visible_tile_indices_excludes_spotlight_overflow_tiles() {
        let aspects = [WIDE; 16];
        let room = Room {
            width_pt: 700.0,
            height_pt: 400.0,
        };
        let shown = visible_tile_indices(&aspects, Some(0), CallLayout::Beside, room);
        assert!(shown.contains(&0), "spotlit tile always stays visible");
        assert!(
            shown.len() < aspects.len(),
            "crowded beside column overflows excess tiles: {}",
            shown.len()
        );
        let grid = visible_tile_indices(&aspects, None, CallLayout::Grid, room);
        assert_eq!(grid.len(), aspects.len(), "grid shows every tile");
    }
}
