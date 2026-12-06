//! The stage grows by itself for what it shows (`docs/design.md` §17.2, §17.12): a camera-off
//! person pinned by hand takes a tile of their own, so the stage grows for every camera beside
//! them; talking never moves it.

use papo_sdk::{CallPhase, LocalAudio, VideoKind, VideoTarget};
use papo_sdk_ui::ClientCall;
use rune::Runtime;

use super::call_camera::{post, with_camera};
use super::calls::{hangout, lumen, open_hangout, sent};
use super::navigation::click;
use super::{FRAME_S, Shell};
use crate::call::control::Command;
use crate::call_spotlight::TileKey;
use crate::call_videos::VideoCommand;
use crate::design::VIDEO_STAGE_MAX_SHARE;

/// The client's call with persons 2 to 7, their cameras on, yours off, `talking` talking.
fn six_cameras(talking: &[u128]) -> ClientCall {
    let others: Vec<u128> = (2..=7).collect();
    let ClientCall::Active(mut call) = crate::call::fixtures::active(
        lumen(),
        7,
        hangout(),
        CallPhase::Connected,
        LocalAudio::Live,
        &others,
        talking,
    ) else {
        unreachable!("an active call");
    };
    for participant in &mut call.participants {
        if participant.user != lumen().user()
            && let Some(device) = participant.device.as_mut()
        {
            device.camera_on = true;
        }
    }
    ClientCall::Active(call)
}

fn stage_pt(rt: &Runtime<Shell>) -> f32 {
    rt.presented(crate::call_stage::STAGE_KEY)
        .expect("the stage")
        .0[3]
}

/// The last video interest sent.
fn last_interest(inbox: &mut tokio::sync::mpsc::UnboundedReceiver<Command>) -> Vec<VideoTarget> {
    sent(inbox)
        .into_iter()
        .rev()
        .find_map(|command| match command {
            Command::Video {
                video: VideoCommand::Interest(targets),
                ..
            } => Some(targets),
            _ => None,
        })
        .unwrap_or_default()
}

/// The app at the size where the stage starts at 473 pt and grows to 735 pt at most, in a call
/// with six cameras and yours off, every tile in Automatic's grid.
fn in_six_camera_call() -> (
    Runtime<Shell>,
    tokio::sync::mpsc::UnboundedReceiver<Command>,
) {
    let (mut rt, mut inbox) = with_camera(true);
    rt.set_viewport((1310.0, 1050.0), 1.0);
    open_hangout(&mut rt);
    post(&mut rt, six_cameras(&[]));
    settle(&mut rt);
    let placed = rt.state.calls.places.stage.placed().expect("placed");
    assert!(placed.plan.everyone, "{placed:?}");
    sent(&mut inbox);
    (rt, inbox)
}

fn settle(rt: &mut Runtime<Shell>) {
    for _ in 0..90 {
        rt.frame(FRAME_S);
    }
}

#[test]
fn pinning_a_camera_off_person_grows_the_stage_for_every_camera_beside_them() {
    let (mut rt, mut inbox) = in_six_camera_call();
    let you = TileKey::camera(lumen().user());
    click(&mut rt, &crate::call_stage::tiles::tile_key(you));
    settle(&mut rt);
    let placed = rt.state.calls.places.stage.placed().expect("placed");
    assert_eq!(placed.spotlit, Some(you));
    let cap_pt = rt.state.conversation_rect[3] * VIDEO_STAGE_MAX_SHARE;
    assert!(stage_pt(&rt) < cap_pt, "room enough under the cap");
    let cameras = placed
        .tiles
        .iter()
        .filter(|tile| tile.kind == VideoKind::Camera && tile.user != lumen().user())
        .count();
    assert_eq!(cameras, 6, "{placed:?} at {}", stage_pt(&rt));
    // Every camera was received in the grid and still is: nothing changes.
    let interest = last_interest(&mut inbox);
    assert!(interest.is_empty(), "no camera dropped: {interest:?}");
}

#[test]
fn talking_never_moves_the_stage_s_height() {
    let (mut rt, _inbox) = in_six_camera_call();
    let before_pt = stage_pt(&rt);
    for talking in [&[3][..], &[], &[5, 6], &[]] {
        post(&mut rt, six_cameras(talking));
        settle(&mut rt);
        assert!((stage_pt(&rt) - before_pt).abs() < 0.5, "{talking:?}");
    }
}
