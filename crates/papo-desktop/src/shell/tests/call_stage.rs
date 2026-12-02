//! The video stage in the shell, headless (`docs/design.md` §17.2): spotlight and its presses, a
//! screen share received and spotlit by itself, a picture that gets stuck, and the stage's
//! Weak and Reconnecting line. No SDK runs: the tests post the SDK's call views and frames
//! themselves.

use std::time::{Duration, Instant};

use papo_sdk::Uuid;
use papo_sdk_ui::ClientCall;
use rune::Runtime;

use super::call_camera::{
    call, frame_to, poll_until_changed, post, said, their_frame, with_camera,
};
use super::calls::{lumen, open_hangout};
use super::navigation::click;
use super::{FRAME_S, Shell, press, tree};
use rune::Key;

/// The client's call with person 2 sharing their screen (camera off).
fn sharing_call(attempt: u64) -> ClientCall {
    let ClientCall::Active(mut view) = call(attempt, false, false) else {
        unreachable!("an active call");
    };
    for participant in &mut view.participants {
        if participant.user == Uuid::from_u128(2)
            && let Some(device) = participant.device.as_mut()
        {
            device.screen_sharing = true;
        }
    }
    ClientCall::Active(view)
}

fn width_of(rt: &Runtime<Shell>, key: &str) -> f32 {
    rt.presented(key).expect("the tile").0[2]
}

#[test]
fn a_press_spotlights_a_tile_and_the_others_go_to_the_column() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, true));
    let theirs = format!("call-tile-{}", Uuid::from_u128(2));
    let yours = format!("call-tile-{}", lumen().user());
    let before = width_of(&rt, &yours);
    assert!(before > 128.5, "the grid: {before}");
    click(&mut rt, &theirs);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    assert!(
        width_of(&rt, &yours) <= 128.5,
        "the others: the 128 pt column"
    );
    assert!(width_of(&rt, &theirs) > 128.5, "the spotlit one: the stage");
    // Again: everyone back.
    click(&mut rt, &theirs);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    assert!((width_of(&rt, &yours) - before).abs() < 1.0);
}

#[test]
fn return_on_a_tile_spotlights_it() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, true));
    let theirs = format!("call-tile-{}", Uuid::from_u128(2));
    let yours = format!("call-tile-{}", lumen().user());
    let focus = theirs.clone();
    // Pressed in the same change: in a headless run the composer's field takes the keyboard
    // back at the next one.
    rt.update(move |_, tx| tx.focus(focus.clone(), true));
    press(&mut rt, Key::Enter);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
    assert!(
        width_of(&rt, &yours) <= 128.5,
        "spotlit from the keyboard: the others in the column"
    );
}

#[test]
fn a_person_s_menu_from_their_screen_closes_when_the_share_stops() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, sharing_call(7));
    let more = format!("call-screen-{}-more", Uuid::from_u128(2));
    click(&mut rt, &more);
    assert!(rt.state.nav.menu.is_some());
    assert!(rt.find(crate::call_card::person_menu::VOLUME_KEY).is_some());
    post(&mut rt, call(7, true, true));
    rt.frame(FRAME_S);
    assert!(
        rt.find(crate::call_card::person_menu::VOLUME_KEY).is_none(),
        "its anchor went with the share"
    );
}

#[test]
fn a_screen_share_is_received_takes_the_spotlight_and_is_named_for_whose_it_is() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, sharing_call(7));
    assert_eq!(said(&mut inbox), ["bind 2 Screen", "interest [2]"]);
    let screen = format!("call-screen-{}", Uuid::from_u128(2));
    let tree_now = tree(&rt);
    assert!(
        tree_now.contains("p2's screen") || tree_now.contains("u2's screen"),
        "{tree_now}"
    );
    let theirs = format!("call-tile-{}", Uuid::from_u128(2));
    assert!(
        width_of(&rt, &screen) > width_of(&rt, &theirs),
        "the newest share is spotlit"
    );
}

#[test]
fn a_picture_with_no_frame_for_2_s_says_weak_connection_and_a_wake_is_asked_for() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    rt.update(|shell, tx| {
        shell.poll_call_videos(0.0, tx);
    });
    their_frame(&mut rt, 64, 36);
    poll_until_changed(&mut rt);
    assert!(!tree(&rt).contains("Weak connection"));
    assert!(
        rt.state.calls.stuck_wake_s.is_some(),
        "a wake for when it would stick"
    );

    rt.state.instants = || Instant::now() + Duration::from_secs(3);
    let changed = std::cell::Cell::new(false);
    rt.update(|shell, tx| changed.set(shell.poll_call_videos(0.0, tx)));
    assert!(changed.get());
    rt.frame(FRAME_S);
    assert!(tree(&rt).contains("Weak connection"), "{}", tree(&rt));
}

#[test]
fn a_still_screen_is_never_called_weak() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, sharing_call(7));
    rt.update(|shell, tx| {
        shell.poll_call_videos(0.0, tx);
    });
    frame_to(&mut rt, papo_sdk::VideoKind::Screen, 64, 36);
    poll_until_changed(&mut rt);
    // A slide nobody touches sends no frame: that says nothing about the connection.
    rt.state.instants = || Instant::now() + Duration::from_secs(30);
    rt.update(|shell, tx| {
        shell.poll_call_videos(0.0, tx);
    });
    rt.frame(FRAME_S);
    assert!(!tree(&rt).contains("Weak connection"), "{}", tree(&rt));
}

#[test]
fn the_video_stage_says_reconnecting_over_a_weak_connection() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    let ClientCall::Active(mut view) = call(7, false, true) else {
        unreachable!("an active call");
    };
    view.connection_quality = Some(papo_sdk::ConnectionQuality::Weak);
    post(&mut rt, ClientCall::Active(view.clone()));
    let tree_now = tree(&rt);
    assert!(tree_now.contains("Weak connection"), "{tree_now}");

    view.transport = papo_sdk::MediaTransportState::Disconnected;
    post(&mut rt, ClientCall::Active(view));
    let tree_now = tree(&rt);
    assert!(tree_now.contains("Reconnecting…"), "{tree_now}");
    assert!(!tree_now.contains("Weak connection"), "Reconnecting wins");
}
