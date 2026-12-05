//! Pure tests for the call viewer's tile selection: which tile is viewed, who the corner shows
//! in Picture alone, and which camera tiles Picture alone subscribes to.

use super::*;
use crate::call::fixtures::user;
use crate::call::shown::PersonAudio;

fn person(n: u128, talking: bool, camera: bool, sharing: bool) -> Person {
    Person {
        user: user(n),
        name: None,
        you: n == 1,
        talking,
        audio: PersonAudio::Heard,
        camera,
        sharing,
    }
}

#[test]
fn the_viewer_shows_its_tile_while_it_is_on_the_stage_else_everyone() {
    let people = [person(2, false, true, true), person(3, false, true, false)];
    let screen = TileKey::screen(user(2));
    assert_eq!(
        viewed(Some(screen), &people).map(|(tile, _)| tile),
        Some(screen)
    );
    let stopped = [person(2, false, true, false), person(3, false, true, false)];
    assert!(
        viewed(Some(screen), &stopped).is_none(),
        "the share stopped"
    );
    assert!(viewed(None, &people).is_none(), "the Grid");
}

#[test]
fn the_talker_shows_only_when_it_isn_t_the_one_on_screen_nor_you() {
    let people = [
        person(1, true, true, false),
        person(2, true, true, true),
        person(3, false, true, false),
    ];
    assert_eq!(
        talking(TileKey::camera(user(2)), &people).map(|person| person.user),
        None,
        "they are on screen, and you don't count"
    );
    assert_eq!(
        talking(TileKey::screen(user(2)), &people).map(|person| person.user),
        Some(user(2)),
        "their screen is: their face goes in the corner"
    );
}

#[test]
fn picture_alone_wants_only_the_featured_tile_the_corner_talker_and_one_recent_talker() {
    let people = [
        person(1, true, true, false),
        person(2, false, true, true),
        person(3, true, true, false),
        person(4, false, true, false),
        person(5, false, true, false),
    ];
    let featured = TileKey::camera(user(2));
    assert_eq!(
        alone_tiles(featured, &people, &[user(3), user(4), user(5)]),
        vec![featured, TileKey::camera(user(3)), TileKey::camera(user(4))],
        "featured, current corner talker, and at most one recent talker"
    );
    // Someone whose camera is off doesn't consume the recent slot.
    let without_cam = [
        person(2, false, true, false),
        person(3, true, false, false),
        person(4, false, true, false),
        person(5, false, true, false),
    ];
    assert_eq!(
        alone_tiles(featured, &without_cam, &[user(3), user(4), user(5)]),
        vec![featured, TileKey::camera(user(4))],
    );
    // Featured screen share: the sharer talking still gets their camera in the corner.
    let sharer_talking = [person(2, true, true, true), person(3, false, true, false)];
    assert_eq!(
        alone_tiles(TileKey::screen(user(2)), &sharer_talking, &[user(2)]),
        vec![TileKey::screen(user(2)), TileKey::camera(user(2))],
    );
}
