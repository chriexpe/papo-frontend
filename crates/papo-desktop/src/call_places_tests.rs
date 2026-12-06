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
    }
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
