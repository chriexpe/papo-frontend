//! Sharing a screen in the shell, headless (`docs/design.md` §17.2): Share screen and Stop
//! sharing on the stage and the call card, the picker's answers (here posted by the test: no
//! portal runs), your share's card, and the system's own stop. The tests read the commands the
//! shell sends.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use papo_sdk::{CallAttemptId, CallWarning, ScreenTransmission};
use papo_sdk_ui::ClientCall;
use rune::Runtime;
use tokio::sync::mpsc;

use super::call_camera::{call, post, with_camera};
use super::calls::{lumen, open_hangout, sent};
use super::navigation::click;
use super::{FRAME_S, Shell, tree};
use crate::call::control::{Command, SharedScreen};
use crate::call_stage::SHARE_KEY;
use crate::shell::call_screen::Pick;
use crate::strings;

/// The call `attempt` with your screen shared as `share`.
fn sharing(attempt: u64, share: Option<ScreenTransmission>) -> ClientCall {
    let ClientCall::Active(mut view) = call(attempt, false, false) else {
        unreachable!("an active call");
    };
    view.screen_share = share;
    ClientCall::Active(view)
}

/// A synthetic picked screen, and whether it was let go.
fn picked_screen() -> (SharedScreen, Arc<AtomicBool>) {
    let released = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&released);
    let screen =
        papo_call::HostScreen::synthetic(papo_call::SyntheticCamera::default(), move || {
            flag.store(true, Ordering::Release);
        });
    (SharedScreen(Arc::new(screen)), released)
}

/// What the share commands sent asked for: `Some(attempt)` to share in it, `None` to stop.
fn shares(inbox: &mut mpsc::UnboundedReceiver<Command>) -> Vec<(u64, bool)> {
    sent(inbox)
        .into_iter()
        .filter_map(|command| match command {
            Command::Share {
                account,
                attempt,
                screen,
            } => {
                assert_eq!(account, lumen());
                Some((attempt.raw(), screen.is_some()))
            }
            _ => None,
        })
        .collect()
}

fn label_of(rt: &Runtime<Shell>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.label)
        .unwrap_or_else(|| panic!("no {key}"))
}

/// A picker answered for call 7, opened by the test as a press would.
fn answered(rt: &mut Runtime<Shell>, picked: Pick) {
    rt.update(move |shell, tx| {
        let (serial, _abandoned) = shell.begin_pick(lumen(), CallAttemptId::from_raw(7));
        shell.screen_picked(serial, picked, tx);
    });
    rt.frame(FRAME_S);
}

#[test]
fn share_screen_turns_to_stop_sharing_which_stops_the_share() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, sharing(7, None));
    assert_eq!(label_of(&rt, SHARE_KEY), strings::call_share(false));
    post(&mut rt, sharing(7, Some(ScreenTransmission::Starting)));
    assert_eq!(label_of(&rt, SHARE_KEY), strings::call_share(true));
    sent(&mut inbox);
    click(&mut rt, SHARE_KEY);
    assert_eq!(shares(&mut inbox), [(7, false)]);
}

#[test]
fn a_picked_screen_is_shared_in_the_call_it_was_pressed_in_only() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    sent(&mut inbox);
    let (screen, released) = picked_screen();
    answered(&mut rt, Pick::Screen(screen));
    assert!(!released.load(Ordering::Acquire), "on its way to the call");
    assert_eq!(shares(&mut inbox), [(7, true)]);

    // Picked after the call changed: let go, its session closed, nothing shared.
    post(&mut rt, call(8, false, false));
    sent(&mut inbox);
    let (screen, released) = picked_screen();
    answered(&mut rt, Pick::Screen(screen));
    assert_eq!(shares(&mut inbox), Vec::<(u64, bool)>::new());
    assert!(released.load(Ordering::Acquire));
}

#[test]
fn closing_the_picker_says_nothing_and_a_failure_says_so() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    answered(&mut rt, Pick::Cancelled);
    assert!(rt.state.notice.is_none());
    answered(&mut rt, Pick::Failed);
    assert!(tree(&rt).contains(strings::call_share_failed()));
    answered(&mut rt, Pick::Unreachable);
    assert!(tree(&rt).contains(strings::call_share_unreachable()));
}

#[test]
fn a_share_that_fails_in_the_call_says_so() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    let ClientCall::Active(mut view) = call(7, false, false) else {
        unreachable!("an active call");
    };
    view.warnings = vec![CallWarning::ScreenShareFailed];
    post(&mut rt, ClientCall::Active(view));
    assert!(tree(&rt).contains(strings::call_share_failed()));
}

#[test]
fn the_system_stopping_the_shared_session_stops_the_share_but_an_earlier_one_nothing() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    let (first, _) = picked_screen();
    answered(&mut rt, Pick::Screen(first));
    let (second, _) = picked_screen();
    answered(&mut rt, Pick::Screen(second));
    post(&mut rt, sharing(7, Some(ScreenTransmission::Sending)));
    sent(&mut inbox);
    // Sessions 1 and 2: the first was replaced, so its close stops nothing.
    rt.update(|shell, _| {
        shell.screen_session_closed(1);
    });
    assert_eq!(shares(&mut inbox), Vec::<(u64, bool)>::new());
    rt.update(|shell, _| {
        shell.screen_session_closed(2);
    });
    assert_eq!(shares(&mut inbox), [(7, false)]);
}

#[test]
fn your_share_is_a_card_with_stop_sharing_never_your_screen() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, sharing(7, Some(ScreenTransmission::Sending)));
    let you =
        crate::call_stage::tiles::tile_key(crate::call_spotlight::TileKey::screen(lumen().user()));
    assert_eq!(label_of(&rt, &you), strings::call_sharing());
    assert!(tree(&rt).contains(strings::call_sharing()));
    let stop = crate::call_stage::your_share::stop_key(&you);
    assert_eq!(label_of(&rt, &stop), strings::call_stop_share());
    sent(&mut inbox);
    click(&mut rt, &stop);
    assert_eq!(shares(&mut inbox), [(7, false)]);
}

#[test]
fn stop_sharing_gives_up_a_picker_still_open() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, sharing(7, Some(ScreenTransmission::Sending)));
    let picker = std::cell::RefCell::new(None);
    rt.update(|shell, _| {
        *picker.borrow_mut() = Some(shell.begin_pick(lumen(), CallAttemptId::from_raw(7)));
    });
    let (serial, mut abandoned) = picker.into_inner().expect("a picker");
    click(&mut rt, SHARE_KEY);
    assert_eq!(shares(&mut inbox), [(7, false)]);
    assert_eq!(
        abandoned.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Closed),
        "its portal dialog is given up"
    );
    // The picker answers after Stop sharing: nothing is shared, its session closes.
    let (screen, released) = picked_screen();
    rt.update(move |shell, tx| {
        shell.screen_picked(serial, Pick::Screen(screen), tx);
    });
    assert!(released.load(Ordering::Acquire));
    assert_eq!(shares(&mut inbox), Vec::<(u64, bool)>::new());
}

#[test]
fn a_failure_answered_after_the_call_ended_says_nothing() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    let picker = std::cell::RefCell::new(None);
    rt.update(|shell, _| {
        *picker.borrow_mut() = Some(shell.begin_pick(lumen(), CallAttemptId::from_raw(7)));
    });
    let (serial, mut abandoned) = picker.into_inner().expect("a picker");
    post(&mut rt, call(8, false, false));
    assert_eq!(
        abandoned.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Closed),
        "the call it was opened in is over: its portal dialog is given up"
    );
    rt.update(move |shell, tx| {
        shell.screen_picked(serial, Pick::Failed, tx);
    });
    rt.frame(FRAME_S);
    assert!(rt.state.notice.is_none());
}

#[test]
fn your_share_alone_in_the_call_viewer_is_its_card() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, sharing(7, Some(ScreenTransmission::Sending)));
    let you =
        crate::call_stage::tiles::tile_key(crate::call_spotlight::TileKey::screen(lumen().user()));
    click(&mut rt, &format!("{you}-full-screen"));
    click(&mut rt, crate::call_viewer::VIEWER_LAYOUT_KEY);
    click(&mut rt, "call-layout-alone");
    let stop = crate::call_stage::your_share::stop_key(
        crate::call_stage::your_share::VIEWER_YOUR_SHARE_KEY,
    );
    assert!(
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some(stop.as_str())),
        "{}",
        tree(&rt)
    );
    sent(&mut inbox);
    click(&mut rt, &stop);
    assert_eq!(shares(&mut inbox), [(7, false)]);
}

#[test]
fn your_share_says_whether_it_is_starting_sent_or_paused() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    let you =
        crate::call_stage::tiles::tile_key(crate::call_spotlight::TileKey::screen(lumen().user()));
    for (transmission, said) in [
        (ScreenTransmission::Starting, strings::call_share_starting()),
        (ScreenTransmission::Sending, strings::call_sharing()),
        (
            ScreenTransmission::SuspendedForBandwidth,
            strings::call_camera_paused(),
        ),
    ] {
        post(&mut rt, sharing(7, Some(transmission)));
        assert_eq!(label_of(&rt, &you), said, "{transmission:?}");
        assert!(tree(&rt).contains(said), "{transmission:?}");
        // Shared all along: the control stops it whatever is sent.
        assert_eq!(
            label_of(&rt, SHARE_KEY),
            strings::call_share(true),
            "{transmission:?}"
        );
    }
}
