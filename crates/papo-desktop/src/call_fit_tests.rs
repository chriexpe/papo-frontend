//! Where tiles land by their own shapes, as placement, growth and the view all read it: portrait,
//! 16 : 9 and wide pictures in a grid, a column beside a spotlight and a row below one.

use super::*;
use crate::call_layout::tile_aspect;
use crate::call_scene::RowPlan;
use crate::design::SCALE_STAGE;

fn portrait() -> f32 {
    tile_aspect(Some(9.0 / 16.0))
}

fn sixteen_by_nine() -> f32 {
    tile_aspect(Some(16.0 / 9.0))
}

fn ultra_wide() -> f32 {
    tile_aspect(Some(21.0 / 9.0))
}

/// A plan in a 742 × 268 pt room (the compact stage's), its column 128 pt wide or its row 116 pt
/// tall.
fn plan(arrangement: Arrangement, places: usize) -> Plan {
    Plan {
        arrangement,
        everyone: false,
        places,
        tiles: Room {
            width_pt: 742.0,
            height_pt: 268.0,
        },
        side_pt: match arrangement {
            Arrangement::Beside => 128.0,
            _ => 116.0,
        },
        row: None::<RowPlan>,
    }
}

const SMALLEST_PT: f32 = SCALE_STAGE.smallest_pt;

#[test]
fn a_16_by_9_picture_in_the_compact_column_counts_as_the_smallest_tile() {
    let beside = plan(Arrangement::Beside, 3);
    let drawn = fitted(&beside, Some(sixteen_by_nine()), &[sixteen_by_nine(); 3]);
    // 128 / (57 / 32), floored: a point short of 72, within the tolerance.
    assert!((drawn.others[0][3] - 71.0).abs() < 0.5, "{drawn:?}");
    assert!(drawn.others_fit(SMALLEST_PT));
    assert!(band_holds(&beside, sixteen_by_nine(), SMALLEST_PT));
    // 864 × 480 (9 : 5) rounds a step wider (58 / 32): 70 pt, still an ordinary camera.
    let nine_by_five = tile_aspect(Some(864.0 / 480.0));
    assert!(band_holds(&beside, nine_by_five, SMALLEST_PT));
    assert!(fitted(&beside, Some(sixteen_by_nine()), &[nine_by_five]).others_fit(SMALLEST_PT));
}

#[test]
fn a_21_by_9_picture_never_fits_the_column_however_tall() {
    let beside = plan(Arrangement::Beside, 2);
    assert!(!band_holds(&beside, ultra_wide(), SMALLEST_PT));
    let drawn = fitted(
        &beside,
        Some(sixteen_by_nine()),
        &[sixteen_by_nine(), ultra_wide()],
    );
    // Rows share one height: the wide one makes both too short.
    assert!(
        drawn.others.iter().all(|rect| rect[3] < SMALLEST_PT - 1.0),
        "{drawn:?}"
    );
    assert!(!drawn.others_fit(SMALLEST_PT));
    let tall = Plan {
        tiles: Room {
            width_pt: 742.0,
            height_pt: 2000.0,
        },
        ..beside
    };
    assert!(!fitted(&tall, Some(sixteen_by_nine()), &[ultra_wide()]).others_fit(SMALLEST_PT));
}

#[test]
fn portraits_and_wide_pictures_fit_a_row_below_and_a_grid() {
    let below = plan(Arrangement::Below, 3);
    assert!(band_holds(&below, ultra_wide(), SMALLEST_PT));
    let mixed = [portrait(), sixteen_by_nine(), ultra_wide()];
    let drawn = fitted(&below, Some(sixteen_by_nine()), &mixed);
    assert!(drawn.others_fit(SMALLEST_PT), "{drawn:?}");
    // In a row every tile is as tall, each as wide as its picture.
    assert!(
        drawn
            .others
            .iter()
            .all(|rect| (rect[3] - drawn.others[0][3]).abs() < 0.5)
    );
    assert!(drawn.others[0][2] < drawn.others[1][2] && drawn.others[1][2] < drawn.others[2][2]);
    let grid = plan(Arrangement::Grid, 3);
    let drawn = fitted(&grid, None, &mixed);
    assert!(drawn.main.is_none());
    assert!(drawn.others_fit(SMALLEST_PT), "{drawn:?}");
}

#[test]
fn a_portrait_in_the_column_is_taller_than_the_planned_tile_and_still_fits() {
    let beside = plan(Arrangement::Beside, 2);
    assert!(band_holds(&beside, portrait(), SMALLEST_PT));
    let drawn = fitted(&beside, Some(sixteen_by_nine()), &[portrait(), portrait()]);
    assert!(drawn.others_fit(SMALLEST_PT), "{drawn:?}");
    assert!(drawn.others.iter().all(|rect| rect[2] <= 128.0));
}

#[test]
fn the_spotlit_picture_and_its_column_sit_together_centred() {
    let beside = plan(Arrangement::Beside, 1);
    let drawn = fitted(&beside, Some(sixteen_by_nine()), &[sixteen_by_nine()]);
    let main = drawn.main.expect("the picture");
    let column = drawn.others[0];
    // The column starts a gap after the picture; its tile is centred in it.
    let column_at = main[0] + main[2] + TILE_GAP_PT;
    assert!(column[0] >= column_at && column[0] + column[2] <= column_at + 128.0);
    // The pair is centred in the room.
    let right_pt = column_at + 128.0;
    assert!(
        (main[0] - (742.0 - right_pt)).abs() <= 1.0,
        "{main:?} {column:?}"
    );
}
