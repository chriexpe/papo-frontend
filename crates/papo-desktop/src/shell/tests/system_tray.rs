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

#[test]
fn a_hidden_start_waits_for_the_tray_and_shows_the_window_when_none_can_show_it() {
    let mut rt = app();
    rt.update(|shell, tx| {
        shell.started_hidden(tx);
        // Before the icon and the watch answer, the tray may still come.
        shell.fake_tray_facts(None, None);
        assert!(!shell.window_unreachable());
        shell.fake_tray_facts(Some(true), None);
        assert!(!shell.window_unreachable());
        shell.fake_tray_facts(Some(true), Some(true));
        assert!(!shell.window_unreachable());
        shell.fake_tray_facts(Some(true), Some(false));
        assert!(shell.window_unreachable(), "no host shows the icon");
        shell.fake_tray_facts(Some(false), None);
        assert!(shell.window_unreachable(), "no icon could be made");
        shell.window_back(tx);
        assert!(!shell.window_unreachable(), "the window shows");
    });
}

fn system_rows(rt: &mut Runtime<Shell>) -> String {
    open(rt);
    click(rt, &format!("settings-nav-{:?}", PageId::General));
    tree(rt)
}

#[test]
fn start_in_the_tray_shows_only_while_start_at_login_is_on_and_the_flip_writes_the_entry() {
    let config = tempfile::tempdir().unwrap();
    let entry = config.path().join("autostart").join("papo.desktop");
    let mut rt = with_tray(true);
    let path = entry.clone();
    rt.update(move |shell, _tx| shell.start_at_login_in(path));
    let off = system_rows(&mut rt);
    assert!(off.contains("Start at login"), "{off}");
    assert!(!off.contains("Start in the tray"), "{off}");
    rt.update(|shell, tx| shell.set_start_at_login_now(true, tx));
    assert!(entry.is_file(), "the autostart entry is written");
    rt.frame(FRAME_S);
    let on = tree(&rt);
    assert!(on.contains("Start in the tray"), "{on}");
    rt.update(|shell, tx| shell.set_start_at_login_now(false, tx));
    assert!(!entry.exists(), "and removed");
}

#[test]
fn a_start_at_login_that_cannot_change_says_so_under_its_row() {
    let config = tempfile::tempdir().unwrap();
    let entry = config.path().join("autostart").join("papo.desktop");
    let mut rt = with_tray(true);
    rt.update(move |shell, _tx| shell.start_at_login_in(entry));
    system_rows(&mut rt);
    // Headless, no SDK runs the change.
    click(&mut rt, &RowId::StartAtLogin.key());
    rt.frame(FRAME_S);
    let tree = tree(&rt);
    assert!(
        tree.contains("Couldn't change starting at login."),
        "{tree}"
    );
    assert!(tree.contains("settings-retry"), "{tree}");
}

#[test]
fn while_the_portal_asks_the_switch_shows_on_and_the_row_says_it_waits() {
    let mut rt = with_tray(true);
    rt.update(|shell, _tx| shell.start_at_login_asking_portal(true));
    let asking = system_rows(&mut rt);
    assert!(
        asking.contains("Waiting for the system to allow it…"),
        "{asking}"
    );
    assert!(
        !asking.contains("Start in the tray"),
        "not before the system allows it: {asking}"
    );
    rt.update(|shell, tx| shell.start_at_login_portal_answered(true, tx));
    rt.frame(FRAME_S);
    let granted = tree(&rt);
    assert!(!granted.contains("Waiting for the system"), "{granted}");
    assert!(!granted.contains("didn't allow"), "{granted}");
    assert!(granted.contains("Start in the tray"), "{granted}");
}

#[test]
fn turning_it_off_through_the_portal_shows_no_waiting_line() {
    let mut rt = with_tray(true);
    rt.update(|shell, _tx| shell.start_at_login_asking_portal(false));
    let asking = system_rows(&mut rt);
    assert!(!asking.contains("Waiting for the system"), "{asking}");
    rt.update(|shell, tx| shell.start_at_login_portal_answered(false, tx));
    rt.frame(FRAME_S);
    let off = tree(&rt);
    assert!(!off.contains("didn't allow"), "{off}");
}

#[test]
fn a_declined_portal_request_turns_the_switch_back_off_and_says_so_until_the_next_change() {
    let mut rt = with_tray(true);
    rt.update(|shell, _tx| shell.start_at_login_asking_portal(true));
    system_rows(&mut rt);
    rt.update(|shell, tx| shell.start_at_login_portal_answered(false, tx));
    rt.frame(FRAME_S);
    let declined = tree(&rt);
    assert!(
        declined.contains("The system didn't allow it."),
        "{declined}"
    );
    assert!(
        !declined.contains("settings-retry"),
        "no Try again: {declined}"
    );
    assert!(!declined.contains("Start in the tray"), "off: {declined}");
    // Headless, the next flip fails at once; it still clears the line.
    click(&mut rt, &RowId::StartAtLogin.key());
    rt.frame(FRAME_S);
    let next = tree(&rt);
    assert!(!next.contains("didn't allow"), "{next}");
}

#[test]
fn a_quit_saves_the_window_once_even_when_its_close_runs_after() {
    use crate::window_size::Sample;
    let mut rt = with_tray(true);
    rt.update(|shell, tx| {
        shell.window_size.reported(Sample {
            physical_px: (1500, 900),
            scale: 1.0,
            maximized: false,
            full_screen: false,
        });
        shell.app_quitting(tx);
        assert!(shell.window_size.closing().is_none(), "the quit saved it");
        assert!(!shell.window.shown());
        // A close hook after the quit's saves nothing twice.
        shell.window_closing(tx);
    });
    assert_eq!(
        rt.state.window_size.opening((360.0, 400.0)).size_pt,
        Some((1500.0, 900.0))
    );
}
