//! A crowded call on the stage, headless (`docs/design.md` §17.12): no more video asked for
//! than the call receives, the rest as avatars in a row whose "+n" opens the people list, and
//! an idle crowded call asks for no frame.

use papo_sdk_ui::ClientCall;
use rune::Runtime;

use super::call_camera::{post, said, with_camera};
use super::calls::{hangout, lumen, open_hangout};
use super::navigation::click;
use super::{FRAME_S, Shell, tree};
use crate::call_stage::avatar_row::ROW_MORE_KEY;
use crate::menu::MENU_KEY;

/// You and persons 2 to `last` in hangout, every other person's camera on.
fn crowded(
    last: u128,
) -> (
    Runtime<Shell>,
    tokio::sync::mpsc::UnboundedReceiver<crate::call::control::Command>,
) {
    let (mut rt, inbox) = with_camera(true);
    open_hangout(&mut rt);
    let others: Vec<u128> = (2..=last).collect();
    let ClientCall::Active(mut call) = crate::call::fixtures::active(
        lumen(),
        7,
        hangout(),
        papo_sdk::CallPhase::Connected,
        papo_sdk::LocalAudio::Live,
        &others,
        &[],
    ) else {
        unreachable!("an active call");
    };
    for participant in &mut call.participants {
        if participant.user != lumen().user()
            && participant.user.as_u128() % 2 == 0
            && let Some(device) = participant.device.as_mut()
        {
            device.camera_on = true;
        }
    }
    post(&mut rt, ClientCall::Active(call));
    for _ in 0..10 {
        rt.frame(FRAME_S);
    }
    (rt, inbox)
}

/// The people the last interest asked video of.
fn last_interest(said: &[String]) -> usize {
    let last = said
        .iter()
        .rev()
        .find(|line| line.starts_with("interest"))
        .expect("an interest was sent");
    last.trim_start_matches("interest [")
        .trim_end_matches(']')
        .split(", ")
        .filter(|each| !each.is_empty())
        .count()
}

#[test]
fn a_crowd_of_cameras_asks_for_no_more_video_than_the_call_receives() {
    let (rt, mut inbox) = crowded(40);
    let asked = last_interest(&said(&mut inbox));
    assert!(asked >= 1, "the featured picture at least");
    assert!(
        asked <= crate::call_engine::received_videos(),
        "{asked} asked for"
    );
    let placed = rt.state.calls.places.stage.placed().expect("placed");
    assert!(placed.more > 0 || placed.row.len() > 1, "{placed:?}");
}

#[test]
fn the_avatar_row_s_more_opens_the_people_list() {
    let (mut rt, _inbox) = crowded(40);
    assert!(tree(&rt).contains("Others in the call"), "{}", tree(&rt));
    click(&mut rt, ROW_MORE_KEY);
    rt.frame(FRAME_S);
    assert!(rt.find(MENU_KEY).is_some());
    assert!(tree(&rt).contains("People in the call"));
}

#[test]
fn an_idle_crowded_call_asks_for_no_frame() {
    let (mut rt, _inbox) = crowded(40);
    for _ in 0..90 {
        rt.frame(FRAME_S);
    }
    assert!(!rt.frame(FRAME_S), "no frame asked for");
}
