//! A camera's real shape decides whether it fits where it was placed (`docs/design.md` §17.12):
//! a 21 : 9 camera beside a spotlight is too short in the column, so once its first frame shows
//! it waits in the avatar row and isn't received; losing its picture then changes nothing, and a
//! row below, which holds it, gives it a tile again.

use papo_sdk::{Uuid, VideoKind, VideoTarget};
use rune::Runtime;
use tokio::sync::mpsc::UnboundedReceiver;

use super::call_camera::{post, with_camera};
use super::call_video_interest::{call_view, camera, video_commands};
use super::calls::{open_hangout, sent};
use super::navigation::click;
use super::{FRAME_S, Shell};
use crate::call::control::Command;
use crate::call_arrangement::Arrangement;
use crate::call_fit::FIT_TOLERANCE_PT;
use crate::call_places::Placement;
use crate::call_spotlight::TileKey;
use crate::call_videos::{VideoCommand, VideoKey};
use crate::design::SCALE_STAGE;

fn user(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// Every call tile drawn now, by key, with its rect.
fn tiles_drawn(rt: &Runtime<Shell>) -> Vec<(String, [f32; 4])> {
    rt.elements()
        .into_iter()
        .filter_map(|element| {
            let key = element.key.as_deref()?;
            let id = key.strip_prefix("call-tile-")?;
            Uuid::parse_str(id).ok()?;
            Some((key.to_owned(), element.rect))
        })
        .collect()
}

/// The interests sent since last read, in order.
fn interests(inbox: &mut UnboundedReceiver<Command>) -> Vec<Vec<VideoTarget>> {
    video_commands(inbox)
        .into_iter()
        .filter_map(|command| match command {
            VideoCommand::Interest(targets) => Some(targets),
            _ => None,
        })
        .collect()
}

/// Steps frames until the window rests; returns how many it took (at most `most`).
fn settle(rt: &mut Runtime<Shell>, most: usize) -> usize {
    (1..=most).find(|_| !rt.frame(FRAME_S)).unwrap_or(most)
}

fn placed(rt: &Runtime<Shell>) -> Placement {
    rt.state
        .calls
        .places
        .stage
        .placed()
        .expect("placed")
        .clone()
}

/// Persons 2 to 4 with their cameras on, 2 spotlit, 3 and 4 in the column beside; then 3's
/// first frame shows, 21 : 9. Returns the app settled.
fn wide_frame_beside() -> (Runtime<Shell>, UnboundedReceiver<Command>) {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(
        &mut rt,
        call_view(7, false, &[2, 3, 4], &[2, 3, 4], &[], &[], &[]),
    );
    click(&mut rt, &format!("call-tile-{}", user(2)));
    settle(&mut rt, 120);
    let before = placed(&rt);
    assert_eq!(before.plan.arrangement, Arrangement::Beside);
    assert!(
        before.tiles.contains(&TileKey::camera(user(3))),
        "{before:?}"
    );
    sent(&mut inbox);
    rt.state
        .calls
        .videos
        .video(VideoKey::Person(user(3), VideoKind::Camera))
        .expect("bound")
        .show_test_frame(840, 360);
    settle(&mut rt, 120);
    (rt, inbox)
}

#[test]
fn a_camera_too_wide_for_the_column_waits_in_the_row_once_its_first_frame_shows() {
    let (mut rt, mut inbox) = wide_frame_beside();
    let settled = placed(&rt);
    assert!(
        !settled.tiles.contains(&TileKey::camera(user(3))),
        "{settled:?}"
    );
    assert!(settled.row.contains(&user(3)), "{settled:?}");
    // What is drawn holds the compact stage's smallest, as drawn, not as planned.
    for (key, rect) in tiles_drawn(&rt) {
        assert!(
            rect[3] >= SCALE_STAGE.smallest_pt - FIT_TOLERANCE_PT,
            "{key}: {rect:?}"
        );
    }
    let asked = interests(&mut inbox);
    let last = asked.last().expect("interest changed");
    assert!(!last.contains(&camera(3)), "{last:?}");
    assert!(
        last.contains(&camera(2)) && last.contains(&camera(4)),
        "{last:?}"
    );
    // Not received, its picture goes (a new route, no frame): its shape stays known, so it
    // stays in the row, nothing is asked again, and the window comes to rest.
    rt.state
        .calls
        .videos
        .video(VideoKey::Person(user(3), VideoKind::Camera))
        .expect("bound")
        .drop_test_picture();
    assert!(settle(&mut rt, 120) < 120, "the window rests");
    assert_eq!(placed(&rt), settled, "nothing moved");
    assert_eq!(
        interests(&mut inbox),
        Vec::<Vec<_>>::new(),
        "nothing asked again"
    );
}

#[test]
fn a_row_below_gives_the_wide_camera_a_tile_again() {
    let (mut rt, mut inbox) = wide_frame_beside();
    sent(&mut inbox);
    click(&mut rt, crate::call_stage::LAYOUT_KEY);
    click(&mut rt, "call-layout-below");
    settle(&mut rt, 120);
    let below = placed(&rt);
    assert_eq!(below.plan.arrangement, Arrangement::Below);
    assert!(below.tiles.contains(&TileKey::camera(user(3))), "{below:?}");
    let asked = interests(&mut inbox);
    assert!(
        asked.last().is_some_and(|last| last.contains(&camera(3))),
        "{asked:?}"
    );
}
