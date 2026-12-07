//! How far a call's stage grows by itself (`docs/design.md` §17.2, §17.12; Christian,
//! 2026-12-02: until its layout is usable, at most its largest share): the least height, in 8 pt
//! steps, at which the planner gives every video received a tile, as drawn at its own shape
//! (`call_fit`): grid tiles at least [`MIN_GRID_TILE_PT`] tall, the faces beside or below a
//! spotlight at least the surface's smallest, the spotlit picture [`MIN_SPOTLIT_PT`]. A picture
//! too wide for the column is no reason to grow (it never fits it: it waits in the avatar row).
//! Only at the most it may grow do other videos past what fits wait there.
//!
//! It grows for videos only: someone talking with the camera off only takes a spare tile, and
//! the avatar row grows nothing, so the stage never changes height between words.
//!
//! Pure: the stage's height is the shell's, the plan `call_scene`'s.

use crate::call_arrangement::Arrangement;
use crate::call_fit::fitted;
use crate::call_layout::{NO_PICTURE_ASPECT, Room};
use crate::call_scene::{Counts, Plan, Surface};
use crate::design::{MIN_GRID_TILE_PT, MIN_SPOTLIT_PT, TILE_GAP_PT};

/// What a stage of one height would draw, as growth weighs it.
pub(crate) struct Planned {
    pub(crate) surface: Surface,
    pub(crate) plan: Plan,
    /// The counts it was planned for: videos only, and a picture pinned by hand.
    pub(crate) counts: Counts,
    /// The spotlit picture's shape, if one is spotlit.
    pub(crate) spotlit: Option<f32>,
    /// The shapes of the videos besides it that can take a place, in the order they would.
    pub(crate) videos: Vec<f32>,
}

#[cfg(test)]
thread_local! {
    pub(crate) static MEASUREMENTS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The least height from `from_pt` up to `to_pt`, in 8 pt steps, at which what the stage would
/// draw is usable; `to_pt` when none is. `room_of` maps a stage height to its tiles' room,
/// `planned` that room to what it would draw.
pub(crate) fn grown_height(
    [from_pt, to_pt]: [f32; 2],
    room_of: impl Fn(f32) -> Room,
    planned: impl Fn(Room) -> Planned,
) -> f32 {
    const STEP_PT: f32 = 8.0;
    #[cfg(test)]
    MEASUREMENTS.update(|count| count + 1);
    let mut height_pt = from_pt;
    while height_pt < to_pt {
        if usable(&planned(room_of(height_pt))) {
            return height_pt;
        }
        height_pt += STEP_PT;
    }
    to_pt.max(from_pt)
}

/// Whether `planned` gives every video that can take a place a tile at least its least height
/// as drawn (`call_fit`), and its spotlit picture room enough.
fn usable(planned: &Planned) -> bool {
    let Planned {
        surface,
        plan,
        counts,
        spotlit,
        videos,
    } = planned;
    let smallest_pt = surface.measures().smallest_pt;
    match plan.arrangement {
        Arrangement::Alone => true,
        Arrangement::Grid if plan.everyone => {
            let squares = counts.everyone.saturating_sub(videos.len());
            let mut shapes = videos.clone();
            shapes.extend(std::iter::repeat_n(NO_PICTURE_ASPECT, squares));
            fitted(plan, None, &shapes).others_fit(MIN_GRID_TILE_PT)
        }
        Arrangement::Grid => {
            plan.places >= counts.earners
                && fitted(plan, None, &videos[..plan.places.min(videos.len())])
                    .others_fit(MIN_GRID_TILE_PT.max(smallest_pt))
        }
        Arrangement::Beside | Arrangement::Below => {
            let mut picture = plan.tiles;
            if !videos.is_empty() {
                let side_pt = plan.side_pt + TILE_GAP_PT;
                if plan.arrangement == Arrangement::Beside {
                    picture.width_pt -= side_pt;
                } else {
                    picture.height_pt -= side_pt;
                }
            }
            plan.places >= videos.len()
                && fitted(plan, *spotlit, videos).others_fit(smallest_pt)
                && spotlit_usable(*spotlit, picture)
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
    use crate::call_layout::tile_aspect;
    use crate::call_places::{VideoShape, without_too_wide};
    use crate::call_scene::{Wanted, plan};

    /// A 16 : 9 picture, as a tile takes it.
    fn wide() -> f32 {
        tile_aspect(Some(16.0 / 9.0))
    }

    /// `count` people, every one with the camera on.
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

    /// What a stage of `room` would draw: the first picture spotlit (unless a grid), the rest
    /// of `shapes` beside it.
    fn planned(room: Room, wanted: Wanted, shapes: &[f32]) -> Planned {
        let surface = Surface::of_channel(room);
        let counts = cameras(shapes.len());
        let (spotlit, others) = match wanted {
            Wanted::Grid => (None, shapes),
            _ => (shapes.first().copied(), &shapes[1..]),
        };
        let videos: Vec<VideoShape> = others
            .iter()
            .map(|&shape| VideoShape {
                shape,
                yours: false,
            })
            .collect();
        let (plan, counts, holds) =
            without_too_wide(surface, room, wanted, counts, &videos, others.len());
        Planned {
            surface,
            plan,
            counts,
            spotlit,
            videos: others
                .iter()
                .zip(holds)
                .filter(|(_, holds)| *holds)
                .map(|(&shape, _)| shape)
                .collect(),
        }
    }

    fn grown(wanted: Wanted, shapes: &[f32], [from_pt, to_pt]: [f32; 2]) -> f32 {
        grown_height([from_pt, to_pt], room_of, |room| {
            planned(room, wanted, shapes)
        })
    }

    #[test]
    fn a_stage_whose_videos_fit_stays_as_it_is() {
        assert_eq!(grown(Wanted::Grid, &[wide(); 4], [300.0, 500.0]), 300.0);
    }

    #[test]
    fn a_stage_grows_until_every_video_has_a_tile_beside_the_picture_and_no_further() {
        let wanted = Wanted::Spotlight(Some(Arrangement::Beside));
        let shapes = [wide(); 6];
        let grown_pt = grown(wanted, &shapes, [200.0, 900.0]);
        assert!(grown_pt > 200.0 && grown_pt < 900.0, "{grown_pt}");
        assert!(usable(&planned(room_of(grown_pt), wanted, &shapes)));
        assert!(!usable(&planned(room_of(grown_pt - 8.0), wanted, &shapes)));
    }

    #[test]
    fn a_grid_grows_until_its_tiles_are_usable_as_drawn() {
        let shapes = [wide(); 6];
        let grown_pt = grown(Wanted::Grid, &shapes, [100.0, 900.0]);
        let room = room_of(grown_pt);
        let plan = plan(Surface::of_channel(room), room, Wanted::Grid, cameras(6));
        let drawn = fitted(&plan, None, &shapes);
        assert!(drawn.others_fit(MIN_GRID_TILE_PT), "{drawn:?}");
    }

    #[test]
    fn a_picture_too_wide_for_the_column_is_no_reason_to_grow() {
        let wanted = Wanted::Spotlight(Some(Arrangement::Beside));
        let with_wide = [wide(), wide(), tile_aspect(Some(21.0 / 9.0))];
        assert_eq!(
            grown(wanted, &with_wide, [300.0, 800.0]),
            grown(wanted, &with_wide[..2], [300.0, 800.0]),
        );
    }

    #[test]
    fn a_stage_grows_at_most_to_its_cap() {
        let wanted = Wanted::Spotlight(Some(Arrangement::Beside));
        assert_eq!(grown(wanted, &[wide(); 40], [300.0, 500.0]), 500.0);
    }
}
