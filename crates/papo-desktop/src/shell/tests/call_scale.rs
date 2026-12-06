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

#[test]
fn a_voice_call_s_stage_grows_into_a_room_of_avatars_and_back() {
    let (mut rt, _inbox) = super::calls::with_room(&[2, 3, 4], &[]);
    open_hangout(&mut rt);
    super::calls::post_call(
        &mut rt,
        7,
        papo_sdk::CallPhase::Connected,
        papo_sdk::LocalAudio::Live,
    );
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    assert!(rt.find("call-strip").is_some(), "the strip, inline");
    click(&mut rt, crate::call_stage::SHRINK_KEY);
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    assert!(rt.find("call-voice-room").is_some(), "grown into its room");
    assert!(
        rt.find(&format!("call-voice-{}", crate::call::fixtures::user(2)))
            .is_some()
    );
    click(&mut rt, crate::call_stage::SHRINK_KEY);
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    assert!(rt.find("call-strip").is_some(), "the strip again");
}

#[test]
fn someone_folded_into_the_strip_s_more_who_starts_talking_comes_up() {
    let people: Vec<u128> = (2..=30).collect();
    let (mut rt, _inbox) = super::calls::with_room(&people, &[]);
    open_hangout(&mut rt);
    for _ in 0..5 {
        rt.frame(FRAME_S);
    }
    let last = crate::call::fixtures::user(29);
    let placed = rt.state.calls.places.strip.placed().expect("placed");
    assert!(placed.more > 0 && !placed.people.contains(&last));
    // Person 29 (heard, odd) starts talking: they take the place of who spoke longest ago.
    let members = people
        .iter()
        .map(|&n| crate::call::fixtures::member(n, n == 29, n % 2 == 0))
        .collect();
    let view = crate::call::fixtures::account_view(
        &[(hangout(), members)],
        &[(hangout(), papo_sdk_ui::VoiceCapability::Allowed)],
    );
    rt.update(move |shell, tx| {
        shell.call_account_posted(lumen(), Some(view), tx);
    });
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    let placed = rt.state.calls.places.strip.placed().expect("placed");
    assert!(placed.people.contains(&last), "{placed:?}");
}

/// The client's call with persons 2 and 3, person 2's camera on, `talking` among them.
fn two_with_camera(talking: &[u128]) -> ClientCall {
    let ClientCall::Active(mut call) = crate::call::fixtures::active(
        lumen(),
        7,
        hangout(),
        papo_sdk::CallPhase::Connected,
        papo_sdk::LocalAudio::Live,
        &[2, 3],
        talking,
    ) else {
        unreachable!("an active call");
    };
    for participant in &mut call.participants {
        if participant.user == crate::call::fixtures::user(2)
            && let Some(device) = participant.device.as_mut()
        {
            device.camera_on = true;
        }
    }
    ClientCall::Active(call)
}

#[test]
fn picture_in_picture_shows_who_talks_off_the_picture_in_its_corner() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, two_with_camera(&[]));
    click(
        &mut rt,
        &crate::channel_pane::channel_key(&super::composer::channel_id(1)),
    );
    let talker = format!("{}-talker", crate::shell::call_floating::FLOATING_VIDEO_KEY);
    assert!(
        rt.find(crate::shell::call_floating::FLOATING_VIDEO_KEY)
            .is_some()
    );
    assert!(rt.find(&talker).is_none(), "nobody talks");
    post(&mut rt, two_with_camera(&[3]));
    assert!(rt.find(&talker).is_some(), "person 3 talks off the picture");
    assert!(tree(&rt).contains("u3, speaking"), "{}", tree(&rt));
}
