//! Call stage selection over time, with the same active-call and talker projections a client sees.
use super::*;
use crate::calls::talkers::tests::view;
use std::time::Duration;

fn user(id: u128) -> Uuid {
    Uuid::from_u128(id)
}
struct Person {
    user: Uuid,
    sharing: bool,
    camera: bool,
    talking: bool,
}
fn with_cameras(present: &[u128], sharing: &[u128], cameras: &[u128]) -> Vec<Person> {
    present
        .iter()
        .map(|n| Person {
            user: user(*n),
            sharing: sharing.contains(n),
            camera: cameras.contains(n),
            talking: false,
        })
        .collect()
}
fn people(present: &[u128], sharing: &[u128]) -> Vec<Person> {
    with_cameras(present, sharing, &[])
}
fn on_stage(people: &[Person]) -> Vec<TileKey> {
    people
        .iter()
        .map(|p| TileKey::camera(p.user))
        .chain(
            people
                .iter()
                .filter(|p| p.sharing)
                .map(|p| TileKey::screen(p.user)),
        )
        .collect()
}
fn observe(spot: &mut Spotlight, attempt: u64, people: &[Person], now: Instant) -> Option<Instant> {
    let ids: Vec<_> = people.iter().map(|p| p.user.as_u128()).collect();
    let talking: Vec<_> = people
        .iter()
        .filter(|p| p.talking)
        .map(|p| p.user.as_u128())
        .collect();
    let mut active = view(attempt, &ids, &talking, &[]);
    for (participant, person) in active.participants.iter_mut().zip(people) {
        let device = participant.device.as_mut().unwrap();
        device.camera_on = person.camera;
        device.screen_sharing = person.sharing;
    }
    let mut talkers = Talkers::new();
    talkers.observe(&active, now);
    spot.observe(Some(&active), &talkers, now)
}
#[test]
fn a_press_spotlights_a_tile_and_a_press_on_it_puts_everyone_back() {
    let mut spot = Spotlight::default();
    let people = people(&[2, 3], &[]);
    observe(&mut spot, 1, &people, Instant::now());
    let on_stage = on_stage(&people);
    assert_eq!(spot.spotlit(&on_stage), None);
    spot.pressed(TileKey::camera(user(2)), &on_stage);
    assert_eq!(spot.spotlit(&on_stage), Some(TileKey::camera(user(2))));
    spot.pressed(TileKey::camera(user(2)), &on_stage);
    assert_eq!(spot.spotlit(&on_stage), None);
}

#[test]
fn the_newest_share_takes_the_spotlight_unless_someone_is_spotlit_by_hand() {
    let mut spot = Spotlight::default();
    let one = people(&[2, 3], &[2]);
    observe(&mut spot, 1, &one, Instant::now());
    assert_eq!(
        spot.spotlit(&on_stage(&one)),
        Some(TileKey::screen(user(2)))
    );

    let two = people(&[2, 3], &[2, 3]);
    observe(&mut spot, 1, &two, Instant::now());
    let on_stage = on_stage(&two);
    assert_eq!(
        spot.spotlit(&on_stage),
        Some(TileKey::screen(user(3))),
        "newest"
    );

    spot.pressed(TileKey::camera(user(2)), &on_stage);
    assert_eq!(spot.spotlit(&on_stage), Some(TileKey::camera(user(2))));
}

#[test]
fn your_own_share_never_takes_the_spotlight() {
    let mut spot = Spotlight::default();
    let people = people(&[1], &[1]);
    observe(&mut spot, 1, &people, Instant::now());
    assert_eq!(spot.spotlit(&on_stage(&people)), None);
}

#[test]
fn show_everyone_puts_every_share_back_until_a_newer_one_starts() {
    let mut spot = Spotlight::default();
    let two = people(&[2, 3], &[2, 3]);
    observe(&mut spot, 1, &two, Instant::now());
    spot.everyone();
    assert_eq!(spot.spotlit(&on_stage(&two)), None);
    // The newest share stops: the older one was put back too.
    let one = people(&[2, 3], &[2]);
    observe(&mut spot, 1, &one, Instant::now());
    assert_eq!(spot.spotlit(&on_stage(&one)), None);
    // A newer one starts.
    let newer = people(&[2, 3, 4], &[2, 4]);
    observe(&mut spot, 1, &newer, Instant::now());
    assert_eq!(
        spot.spotlit(&on_stage(&newer)),
        Some(TileKey::screen(user(4)))
    );
}

#[test]
fn a_spotlit_tile_that_leaves_is_forgotten_and_a_new_call_gives_the_grid_back() {
    let mut spot = Spotlight::default();
    let both = people(&[2, 3], &[]);
    observe(&mut spot, 1, &both, Instant::now());
    spot.pressed(TileKey::camera(user(2)), &on_stage(&both));
    observe(&mut spot, 1, &people(&[3], &[]), Instant::now());
    observe(&mut spot, 1, &both, Instant::now());
    assert_eq!(
        spot.spotlit(&on_stage(&both)),
        None,
        "they left and came back"
    );

    spot.pressed(TileKey::camera(user(2)), &on_stage(&both));
    observe(&mut spot, 2, &both, Instant::now());
    assert_eq!(spot.spotlit(&on_stage(&both)), None, "a new call");
}

#[test]
fn the_featured_picture_is_the_spotlight_else_the_newest_share_else_the_featured_camera() {
    let mut spot = Spotlight::default();
    observe(
        &mut spot,
        1,
        &with_cameras(&[2, 3], &[], &[2]),
        Instant::now(),
    );
    let cameras = with_cameras(&[2, 3], &[], &[2, 3]);
    observe(&mut spot, 1, &cameras, Instant::now());
    assert_eq!(
        spot.featured(&on_stage(&cameras)),
        Some(TileKey::camera(user(2))),
        "the camera already featured stays while nobody talks"
    );
    let shared = with_cameras(&[2, 3], &[2], &[2, 3]);
    observe(&mut spot, 1, &shared, Instant::now());
    let tiles = on_stage(&shared);
    assert_eq!(spot.featured(&tiles), Some(TileKey::screen(user(2))));
    // Put back by Show everyone, the share isn't featured again: the camera is.
    spot.everyone();
    assert_eq!(spot.featured(&tiles), Some(TileKey::camera(user(2))));
    spot.pressed(TileKey::camera(user(2)), &tiles);
    assert_eq!(spot.featured(&tiles), Some(TileKey::camera(user(2))));
}

#[test]
fn show_everyone_is_remembered_until_a_tile_is_spotlit() {
    let mut spot = Spotlight::default();
    observe(&mut spot, 1, &people(&[2, 3], &[]), Instant::now());
    assert!(!spot.everyone_chosen());
    spot.everyone();
    assert!(spot.everyone_chosen());
    spot.pressed(TileKey::camera(user(2)), &on_stage(&people(&[2, 3], &[])));
    assert!(!spot.everyone_chosen());
}

fn talking(present: &[u128], cameras: &[u128], talking: &[u128]) -> Vec<Person> {
    let mut people = with_cameras(present, &[], cameras);
    for person in &mut people {
        person.talking = talking.iter().any(|&n| user(n) == person.user);
    }
    people
}

#[test]
fn the_featured_camera_follows_the_speaker_no_sooner_than_every_three_seconds() {
    let mut spot = Spotlight::default();
    let start = Instant::now();
    let tiles = on_stage(&talking(&[2, 3, 4], &[2, 3, 4], &[]));
    assert_eq!(
        observe(&mut spot, 1, &talking(&[2, 3, 4], &[2, 3, 4], &[3]), start),
        None
    );
    assert_eq!(
        spot.featured(&tiles),
        Some(TileKey::camera(user(3))),
        "the speaker"
    );
    // Someone else talks a second later: they wait their turn.
    let soon = start + Duration::from_secs(1);
    let due = observe(&mut spot, 1, &talking(&[2, 3, 4], &[2, 3, 4], &[4]), soon);
    assert_eq!(due, Some(start + SLOT_SWAP_HOLD));
    assert_eq!(spot.featured(&tiles), Some(TileKey::camera(user(3))));
    // Still talking when the hold ends: featured.
    let later = start + SLOT_SWAP_HOLD;
    assert_eq!(
        observe(&mut spot, 1, &talking(&[2, 3, 4], &[2, 3, 4], &[4]), later),
        None
    );
    assert_eq!(spot.featured(&tiles), Some(TileKey::camera(user(4))));
    // Nobody talking: the picture stays where it is.
    observe(
        &mut spot,
        1,
        &talking(&[2, 3, 4], &[2, 3, 4], &[]),
        later + SLOT_SWAP_HOLD,
    );
    assert_eq!(spot.featured(&tiles), Some(TileKey::camera(user(4))));
}

#[test]
fn a_featured_camera_turned_off_gives_way_at_once() {
    let mut spot = Spotlight::default();
    let start = Instant::now();
    observe(&mut spot, 1, &talking(&[2, 3], &[2, 3], &[2]), start);
    observe(&mut spot, 1, &talking(&[2, 3], &[3], &[]), start);
    assert_eq!(
        spot.featured(&on_stage(&talking(&[2, 3], &[3], &[]))),
        Some(TileKey::camera(user(3)))
    );
}

#[test]
fn someone_featured_who_is_still_talking_stays_whoever_cuts_in() {
    let mut spot = Spotlight::default();
    let start = Instant::now();
    observe(&mut spot, 1, &talking(&[2, 3], &[2, 3], &[3]), start);
    let tiles = on_stage(&talking(&[2, 3], &[2, 3], &[]));
    assert_eq!(spot.featured(&tiles), Some(TileKey::camera(user(3))));
    // 2 cuts in while 3 goes on: no move, however long.
    let due = observe(
        &mut spot,
        1,
        &talking(&[2, 3], &[2, 3], &[2, 3]),
        start + 2 * SLOT_SWAP_HOLD,
    );
    assert_eq!(due, None);
    assert_eq!(spot.featured(&tiles), Some(TileKey::camera(user(3))));
}

#[test]
fn the_newest_speaking_camera_wins_even_when_its_user_sorts_last() {
    let now = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe(&view(1, &[2, 3], &[2], &[]), now);
    let mut active = view(1, &[2, 3], &[2, 3], &[]);
    for person in &mut active.participants {
        person.device.as_mut().unwrap().camera_on = true;
    }
    let later = now + Duration::from_secs(1);
    talkers.observe(&active, later);
    let mut spot = Spotlight::default();
    spot.observe(Some(&active), &talkers, later);
    let tiles = [TileKey::camera(user(2)), TileKey::camera(user(3))];
    assert_eq!(spot.featured(&tiles), Some(tiles[1]));
    spot.observe(None, &talkers, later);
    assert_eq!(spot.featured(&tiles), None);
}
