//! A call while the window goes (`docs/design.md` §17.8), headless: quitting asks "Leave the
//! call and quit?", Cancel keeps both, Leave and quit leaves the call (fenced) and quits;
//! closing to the tray asks nothing, the call goes on and the device is told once; the tray's
//! call items act only on the call they were made for. The tray is a flag here (`fake_tray`).

use papo_sdk::{CallAttemptId, CallPhase, LocalAudio};
use rune::{CloseResponse, Runtime};
use tokio::sync::mpsc;

use super::calls::{lumen, post_call, sent, with_room};
use super::navigation::click;
use super::{FRAME_S, Shell, tree};
use crate::call::Control;
use crate::call::control::Command;
use crate::quit_ask::{CALL_QUIT_KEY, Leaving};

/// In hangout's call, attempt 7, seen from #general, with a tray host showing the icon or not.
fn in_call(tray: bool) -> (Runtime<Shell>, mpsc::UnboundedReceiver<Command>) {
    let (mut rt, mut inbox) = with_room(&[2, 3], &[]);
    rt.update(move |shell, _tx| shell.fake_tray(tray));
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    sent(&mut inbox);
    (rt, inbox)
}

fn controls(commands: &[Command]) -> Vec<Control> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::Control {
                account,
                attempt,
                control,
            } => {
                assert_eq!(
                    (*account, *attempt),
                    (lumen(), CallAttemptId::from_raw(7)),
                    "fenced to the call"
                );
                Some(control.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn quitting_in_a_call_asks_and_cancel_keeps_the_app_and_the_call() {
    let (mut rt, mut inbox) = in_call(true);
    rt.update(|shell, tx| shell.leave_or_ask(Leaving::Quit, tx));
    rt.frame(FRAME_S);
    assert!(rt.find(CALL_QUIT_KEY).is_some());
    rt.update(Shell::toggle_shortcuts);
    assert!(
        !rt.state.shortcuts_open,
        "the app's keys wait behind the question"
    );
    let asked = tree(&rt);
    assert!(asked.contains("Leave the call and quit?"), "{asked}");
    assert!(asked.contains("You're in hangout on Lumen."), "{asked}");
    click(&mut rt, "quit-call-cancel");
    assert!(rt.find(CALL_QUIT_KEY).is_none());
    assert_eq!(rt.shell_request, None, "no quit");
    assert!(sent(&mut inbox).is_empty(), "the call goes on");
}

#[test]
fn leave_and_quit_leaves_the_call_then_quits() {
    let (mut rt, mut inbox) = in_call(true);
    rt.update(|shell, tx| shell.leave_or_ask(Leaving::Quit, tx));
    rt.frame(FRAME_S);
    rt.update(Shell::leave_call_and_quit);
    assert_eq!(controls(&sent(&mut inbox)), [Control::Leave]);
    assert_eq!(rt.shell_request, Some(rune::Shell::Quit));
}

#[test]
fn without_a_tray_the_close_button_asks_too() {
    let (mut rt, _inbox) = in_call(false);
    rt.update(|shell, tx| assert_eq!(shell.close_requested(tx), CloseResponse::Defer));
    assert_eq!(rt.state.leaving_call, Some(Leaving::Close));
}

#[test]
fn closing_to_the_tray_asks_nothing_keeps_the_call_and_the_device_is_told_once_shown() {
    let (mut rt, mut inbox) = in_call(true);
    rt.update(|shell, tx| assert_eq!(shell.close_requested(tx), CloseResponse::Close));
    rt.update(Shell::window_closing);
    assert_eq!(rt.shell_request, None, "no quit");
    assert!(rt.state.leaving_call.is_none(), "nothing asked");
    assert!(sent(&mut inbox).is_empty(), "the call goes on");
    assert!(
        !rt.state.call_tray_notice.told(),
        "nothing showed (no notification server here): not told yet"
    );
    assert!(rt.state.call.active().is_some());
    rt.update(Shell::call_tray_told);
    assert!(rt.state.call_tray_notice.told(), "told once it showed");
}

#[test]
fn a_quit_is_not_a_close_to_the_tray() {
    let (mut rt, _inbox) = in_call(true);
    rt.update(Shell::app_quitting);
    assert!(
        !rt.state.call_tray_notice.told(),
        "quitting says nothing about the tray"
    );
}

#[test]
fn the_tray_s_call_items_act_only_on_their_call() {
    let (mut rt, mut inbox) = in_call(true);
    let call = rt.state.tray_call().expect("the call's items");
    assert_eq!(call.place, "In hangout · Lumen");
    assert!(call.mic_on);
    let menu = crate::system_tray::menu(true, Some(&call));
    assert_eq!(
        menu.len(),
        7,
        "place, mic, Leave, separator, Hide, separator, Quit"
    );
    let mic = call.clone();
    rt.update(move |shell, _tx| shell.tray_call_mic(&mic));
    assert_eq!(controls(&sent(&mut inbox)), [Control::Mute(true)]);
    // A menu made for an earlier call does nothing to this one.
    post_call(&mut rt, 8, CallPhase::Connected, LocalAudio::Live);
    sent(&mut inbox);
    let stale = call.clone();
    rt.update(move |shell, _tx| {
        shell.tray_call_mic(&stale);
        shell.tray_call_leave(&stale);
    });
    assert!(sent(&mut inbox).is_empty());
    let now = rt.state.tray_call().expect("the call's items");
    rt.update(move |shell, _tx| shell.tray_call_leave(&now));
    assert!(matches!(
        sent(&mut inbox).as_slice(),
        [Command::Control {
            control: Control::Leave,
            ..
        }]
    ));
}

#[test]
fn a_call_that_ends_while_asked_leaves_nothing_to_ask_and_papo_quits_as_asked() {
    let (mut rt, _inbox) = in_call(true);
    rt.update(|shell, tx| shell.leave_or_ask(Leaving::Quit, tx));
    rt.frame(FRAME_S);
    rt.update(|shell, tx| {
        shell.client_call_posted(None, tx);
    });
    rt.frame(FRAME_S);
    assert!(rt.find(CALL_QUIT_KEY).is_none());
    assert_eq!(rt.shell_request, Some(rune::Shell::Quit));
}

#[test]
fn a_tray_item_from_an_earlier_call_s_menu_is_nothing() {
    let (rt, _inbox) = in_call(true);
    let call = rt.state.tray_call().expect("the call's items");
    let ids: Vec<String> = crate::system_tray::menu(true, Some(&call))
        .into_iter()
        .filter_map(|item| match item {
            rune::TrayItem::Action { id, .. } => Some(id),
            _ => None,
        })
        .collect();
    assert!(ids.contains(&"call-mic:7".to_owned()), "{ids:?}");
    assert_eq!(
        crate::system_tray::asked(&rune::TrayEvent::Menu("call-leave:7".to_owned())),
        crate::system_tray::Asked::CallLeave(CallAttemptId::from_raw(7))
    );
    assert_eq!(
        crate::system_tray::asked(&rune::TrayEvent::Menu("call-leave:x".to_owned())),
        crate::system_tray::Asked::Nothing
    );
}

#[test]
fn with_uploads_both_questions_are_answered_before_the_call_is_left() {
    let (mut rt, mut inbox) = in_call(true);
    let queue = super::quit_ask::queue_with(papo_sdk::OperationState::Sending);
    rt.update(move |shell, _tx| {
        shell.activity.entry(lumen()).or_default().outgoing = Some(std::sync::Arc::new(queue));
    });
    rt.update(|shell, tx| shell.leave_or_ask(Leaving::Quit, tx));
    rt.update(Shell::leave_call_and_quit);
    rt.frame(FRAME_S);
    assert_eq!(rt.state.leaving, Some(Leaving::Quit), "the upload question");
    assert!(sent(&mut inbox).is_empty(), "the call isn't left yet");
    // Cancel there keeps the app and the call.
    rt.update(|shell, _tx| shell.stay());
    assert!(sent(&mut inbox).is_empty());
    assert_eq!(rt.shell_request, None);
    // Asked again and answered both ways: the call is left, then Papo quits.
    rt.update(|shell, tx| shell.leave_or_ask(Leaving::Quit, tx));
    rt.update(Shell::leave_call_and_quit);
    rt.update(Shell::leave_anyway);
    assert_eq!(controls(&sent(&mut inbox)), [Control::Leave]);
    assert_eq!(rt.shell_request, Some(rune::Shell::Quit));
}
