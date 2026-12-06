//! The first run, headless (`docs/design.md` §7): a device that never saved an account opens at
//! Appearance with the showroom; Continue goes to the server step and "← Appearance" comes back;
//! a device that saved an account never sees the step again, signed out or expired; Settings
//! can't open over the step; the showroom's channels switch, and its samples are let go once the
//! step closes, and it is built again in a new language.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::settings;
use super::*;
use crate::first_run::Step;
use crate::first_run::view::{BACK_KEY, CONTINUE_KEY};
use crate::settings::SETTINGS_KEY;
use crate::showroom;

/// The Appearance step with its showroom built, as the window's setup builds it.
fn appearance_step() -> Runtime<Shell> {
    let mut rt = first_run_appearance();
    rt.update(|shell, _tx| shell.refresh_showroom());
    rt.frame(FRAME_S);
    rt
}

#[test]
fn a_device_that_never_saved_an_account_opens_at_appearance_beside_the_showroom() {
    let rt = appearance_step();
    assert!(rt.find(CONTINUE_KEY).is_some(), "Continue shows");
    assert!(rt.find("showroom").is_some(), "the showroom shows");
    assert!(
        rt.find("sign-in").is_none(),
        "the address waits for Continue"
    );
    let tree = tree(&rt);
    // At the tests' 1000 pt the showroom shows its conversation alone (narrower than its full
    // shell's 1100).
    for name in ["Language", "Theme", "Message spacing", "general"] {
        assert!(tree.contains(name), "{name} in {tree}");
    }
    assert_eq!(
        rt.state.first_run_step(),
        Step::Appearance {
            channel: showroom::GENERAL
        }
    );
}

#[test]
fn continue_goes_to_the_server_step_and_back_to_appearance_keeps_the_showroom() {
    let mut rt = appearance_step();
    rt.update(|shell, _tx| shell.showroom_channel(showroom::TESTING));
    rt.update(|shell, _tx| shell.first_run_continue());
    rt.frame(FRAME_S);
    assert!(rt.find("address").is_some(), "the server step");
    assert!(rt.find(BACK_KEY).is_some(), "with its way back");
    assert!(rt.state.settings().is_none(), "the step's panel closed");
    rt.update(Shell::first_run_back);
    rt.frame(FRAME_S);
    assert!(rt.find(CONTINUE_KEY).is_some());
    assert!(rt.find("address").is_none());
    assert_eq!(
        rt.state.first_run_step(),
        Step::Appearance {
            channel: showroom::TESTING
        },
        "the channel the showroom was on"
    );
}

#[test]
fn a_device_that_saved_an_account_never_shows_appearance_again() {
    let mut rt = app();
    assert_eq!(rt.state.first_run_step(), Step::Off);
    // The last account signed out: the add-account screen, not the Appearance step.
    rt.update(|shell, _tx| {
        shell.accounts_changed(Accounts::default());
    });
    rt.frame(FRAME_S);
    assert_eq!(rt.state.first_run_step(), Step::Off);
    assert!(rt.find(CONTINUE_KEY).is_none());
    assert!(rt.find("address").is_some());
}

#[test]
fn an_expired_session_signs_in_again_without_the_appearance_step() {
    let mut rt = app();
    one_expired(&mut rt);
    assert_eq!(rt.state.first_run_step(), Step::Off);
    assert!(rt.find(CONTINUE_KEY).is_none());
}

#[test]
fn settings_cannot_open_over_the_appearance_step() {
    let mut rt = appearance_step();
    rt.update(Shell::toggle_settings);
    rt.frame(FRAME_S);
    assert!(rt.find(SETTINGS_KEY).is_none(), "no floating panel");
    assert!(rt.find(CONTINUE_KEY).is_some(), "the step stays");
}

#[test]
fn the_showroom_switches_channels_and_shows_only_its_own() {
    let mut rt = appearance_step();
    rt.update(|shell, _tx| shell.showroom_channel(showroom::ARCHIVE));
    rt.frame(FRAME_S);
    let shown = rt.state.shown_sample_messages();
    assert!(!shown.is_empty());
    assert!(
        shown
            .iter()
            .all(|(message, _)| message.channel_id.as_deref()
                == Some(showroom::ARCHIVE.to_string().as_str())),
        "the archive's rows only"
    );
    assert!(
        rt.find("showroom-rows-7061706f-0000-4000-8000-000000000302")
            .is_some()
    );
}

#[test]
fn the_showroom_lets_its_samples_go_once_the_step_closes() {
    let mut rt = appearance_step();
    rt.update(|shell, _tx| {
        shell.poll_samples();
        shell.sample_viewport_moved(0.0, 600.0);
    });
    assert!(rt.state.sample_span.is_some());
    rt.update(|shell, _tx| shell.first_run_continue());
    rt.update(|shell, _tx| {
        shell.poll_samples();
    });
    assert!(rt.state.shown_samples().is_empty());
    assert!(rt.state.sample_span.is_none(), "nothing of theirs plays");
}

#[test]
fn the_showroom_follows_the_language_at_once() {
    let mut rt = appearance_step();
    let before = rt.state.showroom.as_ref().map(|showroom| showroom.locale);
    rt.update(|shell, _tx| {
        crate::strings::use_language(crate::general_settings::Language::Locale("pt-BR"));
        shell.refresh_showroom();
    });
    rt.frame(FRAME_S);
    let after = rt.state.showroom.as_ref().map(|showroom| showroom.locale);
    // Tests keep the source locale's words; that the showroom was built again for the new one
    // is what the language changes.
    assert_ne!(before, after, "built again in the new language");
}

#[test]
fn the_showroom_scrolls_though_its_rows_take_no_press() {
    let mut rt = appearance_step();
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    let rows = "showroom-rows-7061706f-0000-4000-8000-000000000301";
    let top = |rt: &Runtime<Shell>| {
        rt.elements()
            .into_iter()
            .find(|element| element.path.ends_with(&format!("{rows}/#0")))
            .expect("the rows")
            .rect[1]
    };
    let before = top(&rt);
    let [x, y, w, h] = settings::rect(&rt, rows);
    rt.wheel(x + w / 2.0, y + h / 2.0, 400.0);
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    assert_ne!(top(&rt), before, "the wheel scrolls the showroom");
}

#[test]
fn a_narrow_window_shows_the_column_alone_and_wants_none_of_the_showroom() {
    let mut rt = runtime_sized(Accounts::default(), (600.0, 700.0));
    rt.update(|shell, _tx| {
        shell.refresh_showroom();
        shell.poll_samples();
    });
    rt.frame(FRAME_S);
    assert!(rt.find(CONTINUE_KEY).is_some());
    assert!(rt.find("showroom").is_none(), "the column takes the window");
    assert!(
        rt.state.shown_samples().is_empty(),
        "nothing of it is wanted"
    );
    assert!(rt.state.sample_span.is_none(), "nothing of it plays");
}

#[test]
fn the_app_shortcuts_wait_until_the_first_run_is_over() {
    let mut rt = appearance_step();
    let ctrl = Mods {
        cmd: true,
        ctrl: true,
        ..Mods::default()
    };
    for key in [
        KeyEvent {
            key: Key::Command('k'),
            mods: ctrl,
        },
        KeyEvent {
            key: Key::Function(1),
            mods: Mods::default(),
        },
    ] {
        rt.key(key);
        rt.frame(FRAME_S);
    }
    assert!(rt.state.jump.is_none(), "no Jump behind the step");
    assert!(!rt.state.shortcuts_open, "no sheet behind the step");
    rt.update(|shell, _tx| shell.first_run_continue());
    assert!(rt.state.jump.is_none() && !rt.state.shortcuts_open);
}

#[test]
fn back_to_appearance_returns_to_the_sub_page_it_left() {
    let mut rt = appearance_step();
    rt.update(|shell, tx| shell.settings_page(crate::settings::PageId::Shape, tx));
    rt.update(|shell, _tx| shell.first_run_continue());
    rt.update(Shell::first_run_back);
    rt.frame(FRAME_S);
    assert_eq!(
        rt.state
            .settings()
            .map(crate::settings::SettingsPanel::page),
        Some(crate::settings::PageId::Shape)
    );
}

#[test]
fn the_showroom_is_built_only_once_a_surface_shows_it() {
    let mut rt = app();
    rt.update(|shell, _tx| shell.refresh_showroom());
    assert!(rt.state.showroom.is_none(), "nothing shows it");
    super::settings::open(&mut rt);
    assert!(rt.state.showroom.is_some(), "Settings' previews show it");
}
