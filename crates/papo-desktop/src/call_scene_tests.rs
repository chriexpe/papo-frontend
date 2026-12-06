//! The planner against the "calls at scale" mock: its rooms (each surface's tile room) and its
//! rooms of people give the same arrangement, places and avatar row as the mock draws.

use super::*;

/// Each surface's tile room in the mock.
fn room_of(surface: Surface) -> Room {
    let [width_pt, height_pt] = match surface {
        Surface::Here => [674.0, 344.0],
        Surface::Stage => [742.0, 268.0],
        Surface::Tall => [742.0, 628.0],
        Surface::Viewer => [1392.0, 740.0],
    };
    Room {
        width_pt,
        height_pt,
    }
}

/// What Automatic plans for `counts` on `surface`, with a picture to spotlight.
fn automatic(surface: Surface, counts: Counts) -> Plan {
    let room = room_of(surface);
    let wanted = match reading(surface, room, counts) {
        Reading::Grid => Wanted::Grid,
        Reading::Spotlight => Wanted::Spotlight(None),
    };
    plan(surface, room, wanted, counts)
}

/// The mock's "Most cameras" with `people` there: every fourth without a camera, one talking.
fn most_cameras(people: usize) -> Counts {
    let cameras = people - people / 4;
    Counts {
        everyone: people,
        earners: cameras,
        quiet: people - cameras,
        cameras: cameras - 1,
        share: false,
        capped: false,
    }
}

#[test]
fn a_few_cameras_that_fit_make_a_grid_of_everyone() {
    // Four people, two cameras: everyone as a tile, camera off included.
    let counts = Counts {
        everyone: 4,
        earners: 2,
        quiet: 2,
        cameras: 2,
        share: false,
        capped: false,
    };
    let plan = automatic(Surface::Stage, counts);
    assert_eq!(plan.arrangement, Arrangement::Grid);
    assert!(plan.everyone && plan.row.is_none(), "{plan:?}");
}

#[test]
fn cameras_past_what_is_received_never_make_a_grid_of_everyone() {
    // Eight cameras would fit the viewer as a grid of everyone, but only six are received.
    let counts = Counts {
        everyone: 8,
        earners: 6,
        quiet: 2,
        cameras: 8,
        share: false,
        capped: true,
    };
    let plan = plan(
        Surface::Viewer,
        room_of(Surface::Viewer),
        Wanted::Grid,
        counts,
    );
    assert!(!plan.everyone, "{plan:?}");
    assert_eq!(plan.places, 6);
    assert!(plan.row.is_some());
}

#[test]
fn cameras_that_fit_only_over_the_row_tile_the_cameras_and_row_the_rest() {
    // Eight, six cameras, on the compact stage: six tiles of 110 pt, two in the row.
    let plan = automatic(Surface::Stage, most_cameras(8));
    assert_eq!(plan.arrangement, Arrangement::Grid);
    assert!(!plan.everyone);
    assert_eq!(plan.places, 6);
    assert!(plan.row.is_some());
    // Twenty-four in full screen: eighteen tiles, six in the row.
    let plan = automatic(Surface::Viewer, most_cameras(24));
    assert_eq!((plan.arrangement, plan.places), (Arrangement::Grid, 18));
}

#[test]
fn too_many_cameras_for_the_grid_spotlight_the_speaker_with_the_rest_beside() {
    let plan = automatic(Surface::Stage, most_cameras(16));
    assert_eq!(plan.arrangement, Arrangement::Beside);
    assert_eq!(plan.places, 2, "two 72 pt tiles in the 128 pt column");
    assert_eq!(plan.side_pt, 128.0);
    let row = plan.row.expect("the rest in the avatar row");
    assert_eq!(row.avatar_pt, 24.0);
}

#[test]
fn shown_here_is_always_one_picture_and_a_column() {
    assert_eq!(
        reading(Surface::Here, room_of(Surface::Here), most_cameras(48)),
        Reading::Spotlight
    );
    let plan = automatic(Surface::Here, most_cameras(48));
    assert_eq!((plan.arrangement, plan.places), (Arrangement::Beside, 3));
}

#[test]
fn a_share_on_the_tall_stage_puts_its_talkers_below_it() {
    // Sixteen, a share and its two talkers with the camera off.
    let counts = Counts {
        everyone: 17,
        earners: 3,
        quiet: 14,
        cameras: 0,
        share: true,
        capped: false,
    };
    let plan = automatic(Surface::Tall, counts);
    assert_eq!((plan.arrangement, plan.places), (Arrangement::Below, 2));
    assert_eq!(
        plan.side_pt, 116.0,
        "a fifth of the room, within 96 and 150"
    );
}

#[test]
fn one_camera_takes_the_room_alone_and_everyone_else_is_in_the_row() {
    let counts = Counts {
        everyone: 48,
        earners: 1,
        quiet: 47,
        cameras: 1,
        share: false,
        capped: false,
    };
    let plan = automatic(Surface::Viewer, counts);
    assert_eq!(plan.places, 0);
    let row = plan.row.expect("an avatar row");
    // 30 avatars of 40 pt fit across 1392 pt: 29 and "+18".
    assert_eq!(row.fits, 30);
}

#[test]
fn every_earner_that_fits_beside_needs_no_row() {
    // Four, a share and two cameras, everyone earning: the column holds them.
    let counts = Counts {
        everyone: 5,
        earners: 3,
        quiet: 0,
        cameras: 2,
        share: true,
        capped: false,
    };
    let plan = automatic(Surface::Stage, counts);
    assert_eq!((plan.arrangement, plan.places), (Arrangement::Beside, 2));
    assert!(plan.row.is_none());
    assert_eq!(plan.tiles, room_of(Surface::Stage));
}

#[test]
fn the_channel_stage_is_tall_by_its_shape() {
    assert_eq!(Surface::of_channel(room_of(Surface::Stage)), Surface::Stage);
    assert_eq!(Surface::of_channel(room_of(Surface::Tall)), Surface::Tall);
}
