//! A surface's places: video tiles never past what is received (and more once more is), the
//! avatar row and its "+n", and Automatic's reading held through a talker's pause.

use std::time::{Duration, Instant};

use papo_sdk::Uuid;
use papo_sdk_ui::{Talkers, VoiceRoomView};

use super::{Input, SurfacePlaces};
use crate::call::fixtures::{member, user};
use crate::call::shown::{Person, PersonAudio};
use crate::call_arrangement::{Arrangement, CallLayout};
use crate::call_layout::Room;
use crate::call_scene::Surface;
use crate::call_spotlight::TileKey;

/// Persons 2 to `last`, the ones in `cameras` with their camera on.
fn people(last: u128, cameras: &[u128]) -> Vec<Person> {
    (2..=last)
        .map(|n| Person {
            user: user(n),
            name: Some(format!("p{n}")),
            you: false,
            talking: false,
            audio: PersonAudio::Heard,
            camera: cameras.contains(&n),
            sharing: false,
        })
        .collect()
}

/// Talkers that saw persons 2 to `last` arrive in that order.
fn talkers(last: u128) -> Talkers {
    let mut talkers = Talkers::new();
    talkers.observe_room(
        &VoiceRoomView {
            channel: Uuid::from_u128(100),
            participants: (2..=last).map(|n| member(n, false, false)).collect(),
        },
        Instant::now(),
    );
    talkers
}

const VIEWER: Room = Room {
    width_pt: 1392.0,
    height_pt: 740.0,
};

fn input(people: &[Person], received: usize) -> Input<'_> {
    Input {
        surface: Surface::Viewer,
        room: VIEWER,
        people,
        chosen: CallLayout::Grid,
        pinned: None,
        featured: None,
        received,
        shape_of: &sixteen_by_nine,
    }
}

/// Every tile a 16 : 9 picture.
fn sixteen_by_nine(_: TileKey) -> f32 {
    crate::call_layout::tile_aspect(Some(16.0 / 9.0))
}

#[test]
fn video_tiles_stop_at_what_the_call_receives_and_the_rest_wait_in_the_row() {
    let cameras: Vec<u128> = (2..=40).collect();
    let people = people(49, &cameras);
    let talkers = talkers(49);
    let mut places = SurfacePlaces::default();
    places.place(&input(&people, 6), &talkers, Instant::now());
    let placement = places.placed().expect("placed");
    assert_eq!(placement.plan.arrangement, Arrangement::Grid);
    assert_eq!(placement.tiles.len(), 6, "{:?}", placement.tiles);
    assert_eq!(placement.row.len() + placement.more, 48 - 6);
    assert!(placement.more > 0, "a crowded row folds into +n");
}

#[test]
fn a_call_that_receives_more_shows_more_with_nothing_else_to_change() {
    let cameras: Vec<u128> = (2..=40).collect();
    let people = people(49, &cameras);
    let talkers = talkers(49);
    let mut places = SurfacePlaces::default();
    places.place(&input(&people, 12), &talkers, Instant::now());
    assert_eq!(places.placed().expect("placed").tiles.len(), 12);
}

#[test]
fn automatic_holds_its_reading_through_a_change_then_takes_it_up() {
    let t0 = Instant::now();
    let talkers = talkers(9);
    let stage = Room {
        width_pt: 742.0,
        height_pt: 268.0,
    };
    let featured = Some(TileKey::camera(user(2)));
    let place = |places: &mut SurfacePlaces, people: &[Person], at: Instant| {
        let due = places.place(
            &Input {
                surface: Surface::Stage,
                room: stage,
                people,
                chosen: CallLayout::Automatic,
                pinned: None,
                featured,
                received: 6,
                shape_of: &sixteen_by_nine,
            },
            &talkers,
            at,
        );
        (places.placed().expect("placed").plan.arrangement, due)
    };
    let mut places = SurfacePlaces::default();
    // Three cameras of eight: a grid.
    let three = people(9, &[2, 3, 4]);
    assert_eq!(place(&mut places, &three, t0).0, Arrangement::Grid);
    // Two turn theirs off a second later: the spotlight now, but the grid holds 3 s from
    // when it was read.
    let one = people(9, &[2]);
    let t1 = t0 + Duration::from_secs(1);
    let (arrangement, due) = place(&mut places, &one, t1);
    assert_eq!(arrangement, Arrangement::Grid);
    assert_eq!(due, Some(t0 + Duration::from_secs(3)));
    let (arrangement, _) = place(&mut places, &one, t0 + Duration::from_secs(3));
    assert_ne!(arrangement, Arrangement::Grid);
}

/// `talkers` sees persons 2 to `last` at `at`, the ones in `talking` talking.
fn observe(talkers: &mut Talkers, last: u128, talking: &[u128], at: Instant) {
    talkers.observe_room(
        &VoiceRoomView {
            channel: Uuid::from_u128(100),
            participants: (2..=last)
                .map(|n| member(n, talking.contains(&n), false))
                .collect(),
        },
        at,
    );
}

/// The others' videos among the tiles drawn.
fn others_videos(placement: &super::Placement, people: &[Person]) -> usize {
    placement
        .drawn()
        .into_iter()
        .filter(|tile| super::received(*tile, people))
        .count()
}

#[test]
fn a_grid_of_everyone_holds_no_more_cameras_than_are_received() {
    // Eight cameras fit the viewer's grid at its grid height, but the call receives fewer.
    let cameras: Vec<u128> = (2..=9).collect();
    let people = people(9, &cameras);
    let talkers = talkers(9);
    let received = 6;
    let mut places = SurfacePlaces::default();
    places.place(&input(&people, received), &talkers, Instant::now());
    let placement = places.placed().expect("placed");
    assert!(
        others_videos(placement, &people) <= received,
        "{placement:?}"
    );
    assert!(!placement.plan.everyone, "{placement:?}");
    assert_eq!(placement.row.len() + placement.more, 8 - received);
}

#[test]
fn your_camera_s_place_never_goes_to_one_more_received_video() {
    let t0 = Instant::now();
    let cameras: Vec<u128> = (2..=11).collect();
    let mut people = people(40, &cameras);
    people.push(Person {
        user: user(1),
        name: Some("you".to_owned()),
        you: true,
        talking: false,
        audio: PersonAudio::Heard,
        camera: true,
        sharing: false,
    });
    let received = 3;
    let mut talkers = talkers(40);
    // Persons 2 to 4 spoke a while ago; you never did.
    observe(&mut talkers, 40, &[2, 3, 4], t0);
    observe(&mut talkers, 40, &[], t0 + Duration::from_secs(1));
    let mut places = SurfacePlaces::default();
    let at = t0 + Duration::from_secs(2);
    places.place(&input(&people, received), &talkers, at);
    let placement = places.placed().expect("placed");
    assert!(placement.tiles.contains(&TileKey::camera(user(1))));
    assert!(others_videos(placement, &people) <= received);
    // Person 9, waiting with the camera on, starts talking: they take someone else's place, never
    // yours.
    let later = at + Duration::from_secs(4);
    observe(&mut talkers, 40, &[9], later);
    people[7].talking = true;
    places.place(&input(&people, received), &talkers, later);
    let placement = places.placed().expect("placed");
    assert!(
        placement.tiles.contains(&TileKey::camera(user(9))),
        "{placement:?}"
    );
    assert!(
        placement.tiles.contains(&TileKey::camera(user(1))),
        "{placement:?}"
    );
    assert!(
        others_videos(placement, &people) <= received,
        "{placement:?}"
    );
}

#[test]
fn a_talker_s_tile_outlasts_their_ring_by_the_voice_hold() {
    let t0 = Instant::now();
    let mut people = people(40, &[2, 3]);
    let mut talkers = talkers(40);
    let voice = TileKey::camera(user(10));
    let place = |places: &mut SurfacePlaces, people: &[Person], talkers: &Talkers, at| {
        let due = places.place(&input(people, 6), talkers, at);
        (places.placed().expect("placed").tiles.contains(&voice), due)
    };
    let mut places = SurfacePlaces::default();
    // Person 10, camera off, talks: a tile.
    observe(&mut talkers, 40, &[10], t0);
    people[8].talking = true;
    assert!(place(&mut places, &people, &talkers, t0).0);
    // They stop; a moment later their ring is gone, but the tile holds 3 s from the stop.
    let stop = t0 + Duration::from_secs(1);
    observe(&mut talkers, 40, &[], stop);
    people[8].talking = false;
    let (kept, due) = place(
        &mut places,
        &people,
        &talkers,
        stop + Duration::from_secs(1),
    );
    assert!(kept, "held through the pause");
    assert_eq!(due, Some(stop + papo_sdk_ui::VOICE_SLOT_HOLD));
    let (kept, _) = place(
        &mut places,
        &people,
        &talkers,
        stop + papo_sdk_ui::VOICE_SLOT_HOLD,
    );
    assert!(!kept, "gone once the hold ran out");
}

#[test]
fn a_new_spotlit_picture_swaps_places_with_the_old_one_and_nobody_else_moves() {
    let people = people(5, &[2, 3, 4, 5]);
    let talkers = talkers(5);
    let spotlit = |user_n: u128| Input {
        chosen: CallLayout::Beside,
        pinned: Some(TileKey::camera(user(user_n))),
        ..input(&people, 6)
    };
    let mut places = SurfacePlaces::default();
    places.place(&spotlit(2), &talkers, Instant::now());
    let camera = |n: u128| TileKey::camera(user(n));
    assert_eq!(
        places.placed().expect("placed").tiles,
        [camera(3), camera(4), camera(5)]
    );
    places.place(&spotlit(4), &talkers, Instant::now());
    let placement = places.placed().expect("placed");
    assert_eq!(placement.spotlit, Some(camera(4)));
    assert_eq!(placement.tiles, [camera(3), camera(2), camera(5)]);
}

/// Whether `n` shows anywhere: a tile, spotlit, or in the avatar row.
fn shown(placement: &super::Placement, n: u128) -> bool {
    placement.drawn().contains(&TileKey::camera(user(n))) || placement.row.contains(&user(n))
}

#[test]
fn someone_who_stopped_talking_before_any_tile_still_shows_somewhere() {
    let t0 = Instant::now();
    let people = people(4, &[2, 3]);
    let mut talkers = talkers(4);
    observe(&mut talkers, 4, &[4], t0);
    observe(&mut talkers, 4, &[], t0 + Duration::from_secs(1));
    let pinned = Input {
        chosen: CallLayout::Beside,
        pinned: Some(TileKey::camera(user(2))),
        ..input(&people, 6)
    };
    let at = t0 + Duration::from_secs(2);
    let mut fresh = SurfacePlaces::default();
    fresh.place(&pinned, &talkers, at);
    let placement = fresh.placed().expect("placed");
    assert!(shown(placement, 4), "{placement:?}");
    // The same, from a grid of everyone with a tile then pinned.
    let mut from_grid = SurfacePlaces::default();
    from_grid.place(&input(&people, 6), &talkers, at);
    from_grid.place(&pinned, &talkers, at);
    let placement = from_grid.placed().expect("placed");
    assert!(shown(placement, 4), "{placement:?}");
}

#[test]
fn a_quiet_person_spotlit_by_hand_costs_no_camera_its_tile() {
    let people = people(6, &[2, 3, 4]);
    let talkers = talkers(6);
    let mut places = SurfacePlaces::default();
    places.place(
        &Input {
            chosen: CallLayout::Beside,
            pinned: Some(TileKey::camera(user(5))),
            ..input(&people, 6)
        },
        &talkers,
        Instant::now(),
    );
    let placement = places.placed().expect("placed");
    assert_eq!(placement.spotlit, Some(TileKey::camera(user(5))));
    for n in [2, 3, 4] {
        assert!(
            placement.tiles.contains(&TileKey::camera(user(n))),
            "{placement:?}"
        );
    }
}

#[test]
fn cameras_too_wide_for_the_column_past_the_receive_cap_leave_the_column_full() {
    // Ten cameras, six received; persons 9 to 11 send 21 : 9, too wide for the column.
    let cameras: Vec<u128> = (2..=11).collect();
    let people = people(11, &cameras);
    let talkers = talkers(11);
    let ultra = crate::call_layout::tile_aspect(Some(21.0 / 9.0));
    let shape_of = move |tile: TileKey| {
        if tile.user.as_u128() >= 9 {
            ultra
        } else {
            sixteen_by_nine(tile)
        }
    };
    let mut places = SurfacePlaces::default();
    places.place(
        &Input {
            surface: Surface::Viewer,
            room: VIEWER,
            people: &people,
            chosen: CallLayout::Beside,
            pinned: Some(TileKey::camera(user(2))),
            featured: None,
            received: 6,
            shape_of: &shape_of,
        },
        &talkers,
        Instant::now(),
    );
    let placement = places.placed().expect("placed");
    // Person 2 spotlit is one received video, five more are; the viewer's column holds four of
    // them (136 pt tiles in 684 pt), and is full: none of the too-wide ones counted it down.
    assert_eq!(placement.tiles.len(), 4, "{placement:?}");
    assert!(
        placement.tiles.iter().all(|tile| tile.user.as_u128() < 9),
        "{placement:?}"
    );
}

#[test]
fn a_folded_strip_prioritizes_an_unseen_share_then_a_camera() {
    let mut members = people(9, &[8]);
    members.last_mut().unwrap().sharing = true;
    let mut strip = super::PeoplePlaces::default();
    strip.place(&members, 3, &talkers(9), Instant::now());
    let shown = strip.placed().unwrap();
    assert!(shown.people.contains(&user(9)) && shown.people.contains(&user(8)));
    assert_eq!(shown.more, 6);
}
