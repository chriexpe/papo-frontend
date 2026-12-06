//! How far a call's stage grows by itself (`docs/design.md` §17.2, §17.12; Christian,
//! 2026-12-02: until its layout is usable, at most its largest share): the least height, in 8 pt
//! steps, at which the planner gives every video received a tile, grid tiles at least
//! [`MIN_GRID_TILE_PT`] tall and the spotlit picture [`MIN_SPOTLIT_PT`] (the faces beside or
//! below it are never shorter than the surface's smallest, 72 pt or more). Only at the most it
//! may grow do videos past what fits wait in the avatar row.
//!
//! It grows for videos only: someone talking with the camera off only takes a spare tile, and
//! the avatar row grows nothing, so the stage never changes height between words.
//!
//! Pure: the stage's height is the shell's, the plan `call_scene`'s.

use crate::call_arrangement::Arrangement;
use crate::call_layout::Room;
use crate::call_scene::{Counts, Plan, planned_height};
use crate::design::{MIN_GRID_TILE_PT, MIN_SPOTLIT_PT, TILE_GAP_PT};

/// The least height from `from_pt` up to `to_pt`, in 8 pt steps, at which the plan for the room
/// it makes is usable, the spotlit picture of `spotlit_aspect`; `to_pt` when none is. `room_of`
/// maps a stage height to its tiles' room, `planned` that room to its plan and the counts it
/// was made for (videos only, and a picture pinned by hand).
pub(crate) fn grown_height(
    spotlit_aspect: Option<f32>,
    [from_pt, to_pt]: [f32; 2],
    room_of: impl Fn(f32) -> Room,
    planned: impl Fn(Room) -> (Plan, Counts),
) -> f32 {
    const STEP_PT: f32 = 8.0;
    let mut height_pt = from_pt;
    while height_pt < to_pt {
        let (plan, counts) = planned(room_of(height_pt));
        if usable(&plan, counts, spotlit_aspect) {
            return height_pt;
        }
        height_pt += STEP_PT;
    }
    to_pt.max(from_pt)
}

/// Whether `plan` gives every video of `counts` a usable tile, its spotlit picture of `aspect`.
fn usable(plan: &Plan, counts: Counts, aspect: Option<f32>) -> bool {
    match plan.arrangement {
        Arrangement::Alone => true,
        Arrangement::Grid if plan.everyone => {
            planned_height(counts.everyone, plan.tiles) >= MIN_GRID_TILE_PT
        }
        Arrangement::Grid => {
            plan.places >= counts.earners
                && planned_height(plan.places, plan.tiles) >= MIN_GRID_TILE_PT
        }
        Arrangement::Beside | Arrangement::Below => {
            let others = counts.earners.saturating_sub(1);
            let mut picture = plan.tiles;
            if others > 0 {
                let side_pt = plan.side_pt + TILE_GAP_PT;
                if plan.arrangement == Arrangement::Beside {
                    picture.width_pt -= side_pt;
                } else {
                    picture.height_pt -= side_pt;
                }
            }
            plan.places >= others && spotlit_usable(aspect, picture)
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
    use crate::call_scene::{Surface, Wanted, plan};

    const WIDE: f32 = 16.0 / 9.0;

    /// `cameras` people, every one with the camera on.
    fn cameras(count: usize) -> Counts {
        Counts {
            everyone: count,
            earners: count,
            quiet: 0,
            cameras: count,
            share: false,
            capped: false,
        }
    }

    fn room_of(height_pt: f32) -> Room {
        Room {
            width_pt: 900.0,
            height_pt,
        }
    }

    fn grown(counts: Counts, wanted: Wanted, [from_pt, to_pt]: [f32; 2]) -> f32 {
        grown_height(Some(WIDE), [from_pt, to_pt], room_of, |room| {
            (
                plan(Surface::of_channel(room), room, wanted, counts),
                counts,
            )
        })
    }

    #[test]
    fn a_stage_whose_videos_fit_stays_as_it_is() {
        assert_eq!(grown(cameras(4), Wanted::Grid, [300.0, 500.0]), 300.0);
    }

    #[test]
    fn a_stage_grows_until_every_video_has_a_tile_beside_the_picture_and_no_further() {
        let wanted = Wanted::Spotlight(Some(Arrangement::Beside));
        let grown_pt = grown(cameras(6), wanted, [200.0, 900.0]);
        assert!(grown_pt > 200.0 && grown_pt < 900.0, "{grown_pt}");
        let plan = plan_of(room_of(grown_pt), wanted, cameras(6));
        assert!(plan.places >= 5, "{plan:?}");
        let short = plan_of(room_of(grown_pt - 8.0), wanted, cameras(6));
        assert!(!usable(&short, cameras(6), Some(WIDE)), "{short:?}");
    }

    #[test]
    fn a_grid_grows_until_its_tiles_are_usable() {
        let grown_pt = grown(cameras(6), Wanted::Grid, [100.0, 900.0]);
        let plan = plan_of(room_of(grown_pt), Wanted::Grid, cameras(6));
        assert!(plan.everyone || plan.places >= 6, "{plan:?}");
        assert!(
            planned_height(6, plan.tiles) >= MIN_GRID_TILE_PT,
            "{plan:?}"
        );
    }

    #[test]
    fn a_stage_grows_at_most_to_its_cap() {
        let wanted = Wanted::Spotlight(Some(Arrangement::Beside));
        assert_eq!(grown(cameras(40), wanted, [300.0, 500.0]), 500.0);
    }

    fn plan_of(room: Room, wanted: Wanted, counts: Counts) -> Plan {
        plan(Surface::of_channel(room), room, wanted, counts)
    }
}
