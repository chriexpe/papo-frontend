//! Coverage as seen by the shell's timeline watch, read reports, notification watch and keys.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use papo_sdk::{CallPhase, LocalAudio};
use papo_sdk_ui::{TimelineItem, TimelineUpdate};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::navigation::{click, focused};
use super::players::{play_once, player_key, settle, with_youtube};
use super::replying::{item, lia, message_id};
use super::{FRAME_S, Shell, calls, press, settings};
use crate::composer::COMPOSER_KEY;
use crate::timeline::watch::Posted;

#[derive(Clone, Copy, Debug)]
enum Surface {
    Settings,
    Provider,
    Members,
    CallCard,
    Emoji,
    Gif,
}

impl Surface {
    fn prepare(self, rt: &mut Runtime<Shell>) {
        match self {
            Self::Provider => play_once(rt),
            Self::Members => rt.update(|shell, _| {
                shell.window_measured(crate::members_pane::WIDE_WINDOW_PT - 200.0);
            }),
            Self::CallCard => calls::post_call(rt, 7, CallPhase::Connected, LocalAudio::Live),
            _ => {}
        }
        settle(rt);
    }

    fn open(self, rt: &mut Runtime<Shell>) {
        match self {
            Self::Settings => settings::open(rt),
            Self::Provider => {
                let key = player_key(rt);
                rt.update(move |shell, tx| shell.open_player_viewer(key, tx));
            }
            Self::Members => click(rt, crate::shell::header::MEMBERS_BUTTON_KEY),
            Self::CallCard => click(rt, "call-pill-body"),
            Self::Emoji => rt.update(Shell::emoji_button_pressed),
            Self::Gif => rt.update(Shell::gif_button_pressed),
        }
        settle(rt);
    }

    fn is_open(self, shell: &Shell) -> bool {
        match self {
            Self::Settings => shell.settings().is_some(),
            Self::Provider => shell.players.store.viewer().is_some(),
            Self::Members => shell.members().sheet_shown(),
            Self::CallCard => shell.call_card_open(),
            Self::Emoji => shell.emoji_open_for_field(),
            Self::Gif => shell.gif_open(),
        }
    }
}

fn arrival(rt: &mut Runtime<Shell>, n: u128) {
    rt.update(move |shell, tx| {
        let open = shell.tabs.shown().unwrap();
        let update = TimelineUpdate {
            generation: papo_sdk::Generation::for_test(1),
            version: 1,
            diffs: vec![VectorDiff::Append {
                values: [
                    Arc::new(TimelineItem::UnreadMarker {
                        before: message_id(n),
                    }),
                    item(n, lia(), "arrived", None),
                ]
                .into_iter()
                .collect(),
            }],
        };
        assert!(shell.timeline_posted(open.key, open.ticket, Posted::Update(update), tx));
    });
    settle(rt);
}

fn exercise(surface: Surface, window_focused: bool) {
    let mut rt = with_youtube();
    rt.poll = Some(Shell::poll);
    surface.prepare(&mut rt);
    rt.update(move |shell, tx| shell.window_focus(window_focused, tx));
    settle(&mut rt);
    let key = rt.state.tabs.shown().unwrap().key;
    assert!(rt.state.tabs.shown().unwrap().tracker.at_bottom());
    assert_eq!(*rt.state.seen.borrow(), window_focused.then_some(key));
    let prior_focus = focused(&rt);
    surface.open(&mut rt);
    assert!(surface.is_open(&rt.state), "{surface:?} opened");
    assert_eq!(*rt.state.seen.borrow(), None, "{surface:?} opening");
    // This shortcut opens conversation search when the rows are exposed.
    rt.key(KeyEvent {
        key: Key::Command('f'),
        mods: Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.frame(FRAME_S);
    assert!(
        rt.state.shown_search().is_none(),
        "{surface:?} takes the keys"
    );
    assert!(surface.is_open(&rt.state));
    arrival(&mut rt, 6);
    assert!(
        rt.state.report_due_now().is_none(),
        "{surface:?} covers the arrived row"
    );
    assert!(
        rt.state
            .tabs
            .shown()
            .unwrap()
            .reading
            .boundary(message_id(6), false)
            .is_some(),
        "{surface:?} preserves the unread divider for the arrival"
    );
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(!surface.is_open(&rt.state), "{surface:?} closed");
    assert_eq!(
        *rt.state.seen.borrow(),
        window_focused.then_some(key),
        "{surface:?} closing"
    );
    let (_, _, report) = rt
        .state
        .report_due_now()
        .expect("exposure makes rows reportable");
    assert!(
        report.ids.contains(&message_id(6)),
        "{surface:?} newly exposed row"
    );
    let expected_focus = match surface {
        Surface::Settings => crate::settings::SETTINGS_BUTTON_KEY.to_owned(),
        Surface::Provider => crate::timeline::rows::message_part_key(player_key(&rt).message),
        Surface::Members | Surface::Emoji | Surface::Gif => COMPOSER_KEY.to_owned(),
        Surface::CallCard => prior_focus.expect("the modal opens from a focused conversation"),
    };
    assert_eq!(
        focused(&rt).as_deref(),
        Some(expected_focus.as_str()),
        "{surface:?} restores focus"
    );
}

#[test]
fn settings_covers_new_rows() {
    for focused in [true, false] {
        exercise(Surface::Settings, focused);
    }
}

#[test]
fn provider_viewer_covers_new_rows() {
    for focused in [true, false] {
        exercise(Surface::Provider, focused);
    }
}

#[test]
fn members_sheet_covers_new_rows() {
    for focused in [true, false] {
        exercise(Surface::Members, focused);
    }
}

#[test]
fn call_card_covers_new_rows() {
    for focused in [true, false] {
        exercise(Surface::CallCard, focused);
    }
}

#[test]
fn emoji_picker_covers_new_rows() {
    for focused in [true, false] {
        exercise(Surface::Emoji, focused);
    }
}

#[test]
fn gif_picker_covers_new_rows() {
    for focused in [true, false] {
        exercise(Surface::Gif, focused);
    }
}

#[test]
fn docked_members_and_a_connected_call_leave_new_rows_exposed() {
    for focused in [true, false] {
        let mut rt = with_youtube();
        rt.poll = Some(Shell::poll);
        rt.update(move |shell, tx| {
            shell.window_measured(crate::members_pane::WIDE_WINDOW_PT + 100.0);
            shell.window_focus(focused, tx);
        });
        calls::post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
        settle(&mut rt);
        assert!(rt.state.members().docked_shown());
        assert!(!rt.state.call_card_open());
        let key = rt.state.tabs.shown().unwrap().key;
        assert_eq!(*rt.state.seen.borrow(), focused.then_some(key));
        arrival(&mut rt, 6);
        let (_, _, report) = rt.state.report_due_now().expect("new row is exposed");
        assert!(report.ids.contains(&message_id(6)));
        assert!(
            rt.state
                .tabs
                .shown()
                .unwrap()
                .reading
                .boundary(message_id(6), false)
                .is_none()
        );
    }
}
