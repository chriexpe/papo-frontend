//! Closing, hiding and quitting with and without a tray (`docs/design.md`
//! §6, §8 D9 additions), headless: the tray is a flag here (`fake_tray`),
//! as no tray host runs in tests.

use rune::{CloseResponse, Key, KeyEvent, Mods, Runtime};

use super::navigation::click;
use super::settings::open;
use super::*;
use crate::settings::{PageId, RowId};

fn with_tray(host: bool) -> Runtime<Shell> {
    let mut rt = app();
    rt.update(move |shell, _tx| shell.fake_tray(host));
    rt
}

fn ctrl(key: char) -> KeyEvent {
    KeyEvent {
        key: Key::Command(key),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    }
}

#[test]
fn with_a_tray_the_close_button_hides_the_window_and_the_app_runs_on() {
    let mut rt = with_tray(true);
    rt.update(|shell, tx| assert_eq!(shell.close_requested(tx), CloseResponse::Close));
    assert_eq!(rt.shell_request, None, "no quit");
    rt.update(Shell::window_closing);
    assert!(!rt.state.window.shown());
}

#[test]
fn without_a_tray_or_with_close_to_tray_off_the_close_button_quits() {
    let mut none = with_tray(false);
    none.update(|shell, tx| assert_eq!(shell.close_requested(tx), CloseResponse::Close));
    assert_eq!(none.shell_request, Some(rune::Shell::Quit));
    let mut off = with_tray(true);
    off.update(|shell, tx| {
        let mut settings = shell.general.settings().clone();
        settings.close_to_tray = false;
        shell.set_general(settings, None, tx);
    });
    off.update(|shell, tx| assert_eq!(shell.close_requested(tx), CloseResponse::Close));
    assert_eq!(off.shell_request, Some(rune::Shell::Quit));
}

#[test]
fn ctrl_w_hides_to_the_tray_and_ctrl_q_quits() {
    let mut rt = with_tray(true);
    rt.key(ctrl('w'));
    rt.frame(FRAME_S);
    assert_eq!(rt.shell_request, Some(rune::Shell::Close));
    let mut quitting = with_tray(true);
    quitting.key(ctrl('q'));
    quitting.frame(FRAME_S);
    assert_eq!(quitting.shell_request, Some(rune::Shell::Quit));
}

#[test]
fn without_a_tray_close_to_tray_says_why_instead_of_a_switch() {
    let mut rt = with_tray(false);
    open(&mut rt);
    click(&mut rt, &format!("settings-nav-{:?}", PageId::General));
    let tree = tree(&rt);
    assert!(
        tree.contains("No tray on this desktop, so closing quits"),
        "{tree}"
    );
    let row = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(&RowId::CloseToTray.key()))
        .expect("the row");
    assert!(!row.focusable, "nothing to flip");
}
