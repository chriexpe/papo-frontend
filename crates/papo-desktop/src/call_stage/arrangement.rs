//! The tiles of a surface in their places (`docs/design.md` §17.2, §17.12): what `call_places`
//! placed, laid out by `call_layout` (rows at one height, each tile shaped by its picture). A
//! grid fills the tiles' room; a spotlit picture keeps its shape, and the column beside it or
//! the row below it moves to sit against it, the pair centred, so no bars frame it. The avatar
//! row runs along the bottom.
//!
//! Every tile is the room's own child wherever it goes (the grid, the spotlight, the column or
//! row), so the keyboard stays on a tile that moves: focus follows an element's path.
//!
//! Owns where each tile goes; a tile's look is `tiles`', the row's `avatar_row`'s.

use rune::{El, el};

use super::avatar_row::avatar_row;
use super::tiles::{Tile, picture, tile};
use super::{Shown, StagePlace};
use crate::call::shown::{Person, YourCamera};
use crate::call_arrangement::Arrangement;
use crate::call_layout::{Room, layout, tile_aspect};
use crate::call_spotlight::TileKey;
use crate::call_video::CallVideo;
use crate::design::{Look, TILE_GAP_PT, TileInk};

/// The tiles placed for `shown`, in `room`; `camera` is yours.
pub(crate) fn arrangement(
    shown: &Shown<'_>,
    people: &[Person],
    camera: YourCamera,
    room: Room,
    look: &Look,
) -> El {
    let frame = el()
        .key(if shown.place == StagePlace::Viewer {
            "call-viewer-tiles"
        } else {
            "call-tiles"
        })
        .size(room.width_pt.max(0.0), room.height_pt.max(0.0))
        .role("list");
    // Placed the next poll after it is first drawn: an empty room until then.
    let Some(placement) = shown.placement else {
        return frame;
    };
    let ink = TileInk::of(look);
    let drawn = |key: TileKey, spotlit: bool| -> Option<Tile<'_>> {
        let person = people.iter().find(|person| person.user == key.user)?;
        Some(Tile {
            key,
            person,
            spotlit,
        })
    };
    let main: Vec<Tile<'_>> = placement
        .spotlit
        .and_then(|key| drawn(key, true))
        .into_iter()
        .collect();
    let others: Vec<Tile<'_>> = placement
        .tiles
        .iter()
        .filter_map(|&key| drawn(key, false))
        .collect();
    let aspect_of =
        |tile: &Tile<'_>| tile_aspect(picture(shown, tile).and_then(CallVideo::picture_aspect));
    let place = |tiles: &[Tile<'_>], room: Room, [left_pt, top_pt]: [f32; 2]| -> Vec<El> {
        let aspects: Vec<f32> = tiles.iter().map(aspect_of).collect();
        layout(&aspects, room)
            .places(&aspects, room)
            .into_iter()
            .zip(tiles)
            .map(|([x, y, width, height], each)| {
                tile(shown, each, camera, [width, height], &ink, look).pin(
                    Some(left_pt + x),
                    Some(top_pt + y),
                    None,
                    None,
                )
            })
            .collect()
    };
    let plan = placement.plan;
    let mut els: Vec<El> = match plan.arrangement {
        Arrangement::Grid => place(&others, plan.tiles, [0.0, 0.0]),
        _ if others.is_empty() => place(&main, plan.tiles, [0.0, 0.0]),
        Arrangement::Alone => place(&main, plan.tiles, [0.0, 0.0]),
        side @ (Arrangement::Beside | Arrangement::Below) => {
            let aspects: Vec<f32> = main.iter().map(aspect_of).collect();
            let pair = pair(side, plan.tiles, plan.side_pt, &aspects);
            let mut els = place(&main, pair.main, pair.main_at);
            els.extend(place(&others, pair.others, pair.others_at));
            els
        }
    };
    if let Some(row) = plan.row {
        els.push(avatar_row(
            shown,
            people,
            placement,
            row,
            [room.width_pt, room.height_pt],
            look,
        ));
    }
    frame.children(els)
}

/// A spotlit picture and the others beside or below it: each one's room and where it starts.
struct Pair {
    main: Room,
    main_at: [f32; 2],
    others: Room,
    others_at: [f32; 2],
}

/// The picture of `aspects` and the column beside it (`side_pt` wide) or the row below it
/// (`side_pt` tall) in `room`: the picture keeps its shape, and the others sit against it, the
/// pair centred, so no bars frame it (§17.12).
fn pair(side: Arrangement, room: Room, side_pt: f32, aspects: &[f32]) -> Pair {
    let fitted = |room: Room| -> [f32; 2] {
        let laid = layout(aspects, room);
        let width = aspects.first().map_or(0.0, |&aspect| laid.width_pt(aspect));
        [width, laid.height_pt]
    };
    if side == Arrangement::Beside {
        let [width_pt, _] = fitted(Room {
            width_pt: room.width_pt - side_pt - TILE_GAP_PT,
            height_pt: room.height_pt,
        });
        let left = ((room.width_pt - width_pt - TILE_GAP_PT - side_pt) / 2.0)
            .floor()
            .max(0.0);
        return Pair {
            main: Room {
                width_pt,
                height_pt: room.height_pt,
            },
            main_at: [left, 0.0],
            others: Room {
                width_pt: side_pt,
                height_pt: room.height_pt,
            },
            others_at: [left + width_pt + TILE_GAP_PT, 0.0],
        };
    }
    let [_, height_pt] = fitted(Room {
        width_pt: room.width_pt,
        height_pt: room.height_pt - side_pt - TILE_GAP_PT,
    });
    let top = ((room.height_pt - height_pt - TILE_GAP_PT - side_pt) / 2.0)
        .floor()
        .max(0.0);
    Pair {
        main: Room {
            width_pt: room.width_pt,
            height_pt,
        },
        main_at: [0.0, top],
        others: Room {
            width_pt: room.width_pt,
            height_pt: side_pt,
        },
        others_at: [0.0, top + height_pt + TILE_GAP_PT],
    }
}
