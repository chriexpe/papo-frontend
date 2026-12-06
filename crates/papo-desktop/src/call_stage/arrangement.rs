//! The tiles of a surface in their places (`docs/design.md` §17.2, §17.12): what `call_places`
//! placed, where `call_fit` puts it (the same geometry placement checked), and the avatar row
//! along the bottom.
//!
//! Every tile is the room's own child wherever it goes (the grid, the spotlight, the column or
//! row), so the keyboard stays on a tile that moves: focus follows an element's path.
//!
//! Owns where each tile goes; a tile's look is `tiles`', the row's `avatar_row`'s.

use rune::{El, el};

use super::avatar_row::avatar_row;
use super::tiles::{Tile, tile};
use super::{Shown, StagePlace};
use crate::call::shown::{Person, YourCamera};
use crate::call_fit::fitted;
use crate::call_layout::Room;
use crate::call_spotlight::TileKey;
use crate::design::{Look, TileInk};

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
    let aspect_of = |tile: &Tile<'_>| shown.videos.tile_shape(tile.key, tile.person);
    let plan = placement.plan;
    let main_aspect = main.first().map(aspect_of);
    let other_aspects: Vec<f32> = others.iter().map(aspect_of).collect();
    let fitted = fitted(&plan, main_aspect, &other_aspects);
    let pinned = |each: &Tile<'_>, [x, y, width, height]: [f32; 4]| {
        tile(shown, each, camera, [width, height], &ink, look).pin(Some(x), Some(y), None, None)
    };
    let mut els: Vec<El> = main
        .first()
        .zip(fitted.main)
        .map(|(each, rect)| pinned(each, rect))
        .into_iter()
        .collect();
    els.extend(
        others
            .iter()
            .zip(fitted.others)
            .map(|(each, rect)| pinned(each, rect)),
    );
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
