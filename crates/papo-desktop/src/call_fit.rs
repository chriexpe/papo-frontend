//! Where a plan's tiles land, by their own shapes (`docs/design.md` §17.2, §17.12): the grid
//! fills the tiles' room; a spotlit picture keeps its shape, and the column beside it or the
//! row below it sits against it, the pair centred, so no bars frame it. Each tile is shaped by
//! its picture (`call_layout`), so the planner's 16 : 9 counts are only a first guess: what is
//! drawn here is what placement checks against the surface's smallest tile, what the stage
//! grows for, and what the view draws.
//!
//! Pure: shapes and a plan in, rects out (from the tiles' room's top left).

use crate::call_arrangement::Arrangement;
use crate::call_layout::{Room, layout};
use crate::call_scene::Plan;
use crate::design::TILE_GAP_PT;

/// A tile may be drawn this much under its surface's smallest and still count as at least it:
/// shapes are kept to 1/32 steps and the rows' height is floored, so in the 128 pt column
/// (planned 72 pt) a 16 : 9 picture draws 71 pt and a 9 : 5 one (864 × 480, a common webcam
/// mode) 70 pt; both are ordinary cameras. The column's cut is then about 1.83 wide for 1 tall
/// on the compact stage, 1.85 on the tall stage and 2 in the viewer.
pub(crate) const FIT_TOLERANCE_PT: f32 = 2.0;

/// The tiles drawn: the spotlit picture's rect, if one is drawn, and the others', in order.
/// Each is `[x, y, width, height]`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fitted {
    pub(crate) main: Option<[f32; 4]>,
    pub(crate) others: Vec<[f32; 4]>,
}

impl Fitted {
    /// Whether every tile beside the spotlit picture is at least `smallest_pt` tall.
    pub(crate) fn others_fit(&self, smallest_pt: f32) -> bool {
        self.others
            .iter()
            .all(|rect| rect[3] >= smallest_pt - FIT_TOLERANCE_PT)
    }
}

/// The tiles of `plan`: the spotlit picture of `main` (none in a grid) and the others of
/// `others`, each a tile's shape (`call_layout::tile_aspect`).
pub(crate) fn fitted(plan: &Plan, main: Option<f32>, others: &[f32]) -> Fitted {
    let room = plan.tiles;
    let alone = |aspect: f32| place(&[aspect], room, [0.0, 0.0]).pop();
    match (plan.arrangement, main) {
        (Arrangement::Grid, _) | (_, None) => Fitted {
            main: None,
            others: place(others, room, [0.0, 0.0]),
        },
        (Arrangement::Alone, Some(main)) => Fitted {
            main: alone(main),
            others: Vec::new(),
        },
        (_, Some(main)) if others.is_empty() => Fitted {
            main: alone(main),
            others: Vec::new(),
        },
        (side, Some(main)) => {
            let pair = pair(side, room, plan.side_pt, main);
            Fitted {
                main: place(&[main], pair.main, pair.main_at).pop(),
                others: place(others, pair.others, pair.others_at),
            }
        }
    }
}

/// Whether a tile of `aspect` can be drawn at least `smallest_pt` tall in `plan`'s side band
/// at all: a column is only so wide, so a picture too wide for it is too short in it however
/// tall the stage grows. A row or a grid widens a tile as far as the room does.
pub(crate) fn band_holds(plan: &Plan, aspect: f32, smallest_pt: f32) -> bool {
    plan.arrangement != Arrangement::Beside
        || (plan.side_pt / aspect).floor() >= smallest_pt - FIT_TOLERANCE_PT
}

/// `aspects` laid out in `room`, from `[left_pt, top_pt]`.
fn place(aspects: &[f32], room: Room, [left_pt, top_pt]: [f32; 2]) -> Vec<[f32; 4]> {
    layout(aspects, room)
        .places(aspects, room)
        .into_iter()
        .map(|[x, y, width, height]| [left_pt + x, top_pt + y, width, height])
        .collect()
}

/// A spotlit picture and the others beside or below it: each one's room and where it starts.
struct Pair {
    main: Room,
    main_at: [f32; 2],
    others: Room,
    others_at: [f32; 2],
}

/// The picture of `aspect` and the column beside it (`side_pt` wide) or the row below it
/// (`side_pt` tall) in `room`: the picture keeps its shape, and the others sit against it, the
/// pair centred, so no bars frame it (§17.12).
fn pair(side: Arrangement, room: Room, side_pt: f32, aspect: f32) -> Pair {
    let fitted = |room: Room| -> [f32; 2] {
        let laid = layout(&[aspect], room);
        [laid.width_pt(aspect), laid.height_pt]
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

#[cfg(test)]
#[path = "call_fit_tests.rs"]
mod tests;
