//! The call's keys in the shell, headless (`docs/design.md` §17.9, §17.10): Ctrl+⇧M and Ctrl+⇧H
//! from the composer, the push-to-talk key held and let go, lost with the window's keyboard and
//! heard through a dialog, a modifier key alone, and the Push to talk key row listening for a
//! key without pushing to talk.

use papo_sdk::{CallPhase, InputMode, LocalAudio, PushToTalkSource};
use rune::{Key, KeyEvent, Modifier, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use tokio::sync::mpsc;

use super::calls::{lumen, open_hangout, post_call, sent, with_room_from};
use super::composer::{in_general_from, load};
use super::navigation::click;
use super::{FRAME_S, Shell, app_with_window_keys};
use crate::call::control::Command;
use crate::call::{Control, PushToTalkInput};
use crate::call_keys::Listening;
use crate::push_to_talk_key::PushToTalkKey;
use crate::settings::RowId;

/// In hangout's call, connected with the microphone on, in `mode` with `key` bound.
pub(super) fn in_call(
    mode: InputMode,
    key: Option<PushToTalkKey>,
) -> (Runtime<Shell>, mpsc::UnboundedReceiver<Command>) {
    let mut general = in_general_from(app_with_window_keys());
    load(&mut general, "");
    let (mut rt, mut inbox) = with_room_from(general, &[2, 3], &[]);
    open_hangout(&mut rt);
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    rt.update(move |shell, tx| {
        let mut next = shell.voice_settings().clone();
        next.input.input.mode = mode;
        next.input.key = key;
        shell.set_voice(next, None, tx);
    });
    rt.frame(FRAME_S);
    sent(&mut inbox);
    (rt, inbox)
}

pub(super) fn f9() -> PushToTalkKey {
    PushToTalkKey::offered(
        &KeyEvent {
            key: Key::Function(9),
            mods: Mods::default(),
        },
        Some(PhysicalKeyCode::F9),
    )
    .unwrap()
}

/// F9 goes down (`repeat` for the system's repeat), or comes up.
pub(super) fn f9_key(rt: &mut Runtime<Shell>, pressed: bool, repeat: bool) {
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::F9,
            mods: Mods::default(),
            pressed,
            repeat,
            text: None,
            consumed_mods: Mods::default(),
        },
        KeyEvent {
            key: Key::Function(9),
            mods: Mods::default(),
        },
        None,
    );
    rt.frame(FRAME_S);
}

/// What the shell told the call of push to talk, in order.
pub(super) fn pushes(inbox: &mut mpsc::UnboundedReceiver<Command>) -> Vec<PushToTalkInput> {
    sent(inbox)
        .into_iter()
        .filter_map(|command| match command {
            Command::Control {
                control: Control::PushToTalk(input),
                ..
            } => Some(input),
            _ => None,
        })
        .collect()
}

pub(super) fn source(raw: u64) -> PushToTalkSource {
    PushToTalkSource::from_raw(raw)
}

#[test]
fn ctrl_shift_m_and_h_turn_the_microphone_and_the_sound_from_the_composer() {
    let (mut rt, mut inbox) = in_call(InputMode::VoiceActivity, None);
    let chord = |letter| KeyEvent {
        key: Key::Command(letter),
        mods: Mods {
            ctrl: true,
            cmd: true,
            shift: true,
            ..Mods::default()
        },
    };
    rt.key(chord('m'));
    rt.frame(FRAME_S);
    rt.key(chord('h'));
    rt.frame(FRAME_S);
    let controls: Vec<_> = sent(&mut inbox)
        .into_iter()
        .filter_map(|command| match command {
            Command::Control {
                account, control, ..
            } if account == lumen() => Some(control),
            _ => None,
        })
        .collect();
    assert_eq!(controls, [Control::Mute(true), Control::SoundOff(true)]);
}

#[test]
fn the_key_holds_while_down_and_its_repeats_send_nothing_more() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    f9_key(&mut rt, true, false);
    f9_key(&mut rt, true, true);
    f9_key(&mut rt, true, true);
    f9_key(&mut rt, false, false);
    assert_eq!(
        pushes(&mut inbox),
        [
            PushToTalkInput::Pressed(source(0)),
            PushToTalkInput::Released(source(0))
        ]
    );
}

#[test]
fn in_voice_activity_the_key_pushes_nothing() {
    let (mut rt, mut inbox) = in_call(InputMode::VoiceActivity, Some(f9()));
    f9_key(&mut rt, true, false);
    f9_key(&mut rt, false, false);
    assert_eq!(pushes(&mut inbox), []);
}

#[test]
fn losing_the_window_s_keyboard_lets_a_held_key_go_at_once() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    f9_key(&mut rt, true, false);
    rt.update(|shell, tx| shell.window_focus(false, tx));
    rt.frame(FRAME_S);
    // Its release, should one come back, holds nothing.
    rt.update(|shell, tx| shell.window_focus(true, tx));
    f9_key(&mut rt, false, false);
    assert_eq!(
        pushes(&mut inbox),
        [
            PushToTalkInput::Pressed(source(0)),
            PushToTalkInput::Lost(source(0))
        ]
    );
}

#[test]
fn a_dialog_opening_while_the_key_is_held_still_hears_it_come_up() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    f9_key(&mut rt, true, false);
    rt.update(Shell::toggle_shortcuts);
    rt.frame(FRAME_S);
    f9_key(&mut rt, false, false);
    // Pressed again inside the dialog, and let go there.
    f9_key(&mut rt, true, false);
    f9_key(&mut rt, false, false);
    assert_eq!(
        pushes(&mut inbox),
        [
            PushToTalkInput::Pressed(source(0)),
            PushToTalkInput::Released(source(0)),
            PushToTalkInput::Pressed(source(0)),
            PushToTalkInput::Released(source(0)),
        ]
    );
}

#[test]
fn a_modifier_key_alone_pushes_to_talk() {
    let (mut rt, mut inbox) = in_call(
        InputMode::PushToTalk,
        Some(PushToTalkKey::Modifier(Modifier::ControlRight)),
    );
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::ControlRight,
                mods: Mods {
                    ctrl: pressed,
                    cmd: pressed,
                    ..Mods::default()
                },
                pressed,
                repeat: false,
                text: None,
                consumed_mods: Mods::default(),
            },
            KeyEvent {
                key: Key::Modifier {
                    modifier: Modifier::ControlRight,
                    pressed,
                },
                mods: Mods::default(),
            },
            None,
        );
        rt.frame(FRAME_S);
    }
    assert_eq!(
        pushes(&mut inbox),
        [
            PushToTalkInput::Pressed(source(0)),
            PushToTalkInput::Released(source(0))
        ]
    );
}

#[test]
fn the_key_row_listens_refuses_a_key_that_types_and_binds_one_that_does_not() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, None);
    rt.update(Shell::open_voice_settings);
    rt.frame(FRAME_S);
    click(&mut rt, &RowId::PushToTalkKey.key());
    rt.update(|shell, _tx| assert_eq!(shell.push_to_talk_listening(), Listening::Waiting));
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::KeyA,
            mods: Mods::default(),
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        KeyEvent {
            key: Key::Text("a".into()),
            mods: Mods::default(),
        },
        Some('a'),
    );
    rt.frame(FRAME_S);
    rt.update(|shell, _tx| {
        assert_eq!(
            shell.push_to_talk_listening(),
            Listening::Refused(crate::push_to_talk_key::Refused::Types)
        );
    });
    // The key it binds never pushes to talk as it is bound, nor as it comes up.
    f9_key(&mut rt, true, false);
    f9_key(&mut rt, false, false);
    rt.update(|shell, _tx| {
        assert_eq!(shell.push_to_talk_listening(), Listening::Off);
        assert_eq!(shell.voice_settings().input.key, Some(f9()));
    });
    assert_eq!(pushes(&mut inbox), []);
    f9_key(&mut rt, true, false);
    assert_eq!(
        pushes(&mut inbox),
        [PushToTalkInput::Pressed(source(1))],
        "a key bound anew holds as a new source"
    );
}

/// Right Alt goes down or comes up.
fn right_alt(rt: &mut Runtime<Shell>, pressed: bool) {
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::AltRight,
            mods: Mods {
                alt: pressed,
                ..Mods::default()
            },
            pressed,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        KeyEvent {
            key: Key::Modifier {
                modifier: Modifier::AltRight,
                pressed,
            },
            mods: Mods::default(),
        },
        None,
    );
    rt.frame(FRAME_S);
}

#[test]
fn the_row_binds_a_modifier_alone_as_it_comes_up_and_stops_listening_with_its_mode() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, None);
    rt.update(Shell::open_voice_settings);
    rt.frame(FRAME_S);
    click(&mut rt, &RowId::PushToTalkKey.key());
    right_alt(&mut rt, true);
    rt.update(|shell, _tx| assert_eq!(shell.voice_settings().input.key, None, "not yet"));
    right_alt(&mut rt, false);
    rt.update(|shell, _tx| {
        assert_eq!(
            shell.voice_settings().input.key,
            Some(PushToTalkKey::Modifier(Modifier::AltRight))
        );
    });
    assert_eq!(pushes(&mut inbox), []);

    click(&mut rt, &RowId::PushToTalkKey.key());
    rt.update(|shell, tx| {
        shell.settings_change(
            crate::settings::Change::InputMode(InputMode::VoiceActivity),
            tx,
        );
        assert_eq!(
            shell.push_to_talk_listening(),
            Listening::Off,
            "its row went"
        );
    });
}

#[test]
fn ime_composition_in_the_composer_does_not_swallow_a_held_ptt_release() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    // Press PTT while focused on the composer, then start IME composition and release PTT.
    f9_key(&mut rt, true, false);
    rt.ime(rune::Ime::Preedit(
        "かん".to_owned(),
        Some((0, 6)),
        Vec::new(),
    ));
    rt.frame(FRAME_S);
    f9_key(&mut rt, false, false);
    // Commit composition afterwards and confirm normal IME text still lands untouched.
    rt.ime(rune::Ime::Commit("漢".to_owned()));
    rt.frame(FRAME_S);
    assert_eq!(
        pushes(&mut inbox),
        [
            PushToTalkInput::Pressed(source(0)),
            PushToTalkInput::Released(source(0)),
        ]
    );
    // Also press and release PTT while an IME preedit is already active.
    rt.ime(rune::Ime::Preedit(
        "に".to_owned(),
        Some((0, 3)),
        Vec::new(),
    ));
    rt.frame(FRAME_S);
    f9_key(&mut rt, true, false);
    f9_key(&mut rt, false, false);
    rt.ime(rune::Ime::Commit("二".to_owned()));
    rt.frame(FRAME_S);
    assert_eq!(
        pushes(&mut inbox),
        [
            PushToTalkInput::Pressed(source(0)),
            PushToTalkInput::Released(source(0)),
        ]
    );
}

#[test]
fn focus_loss_and_hide_during_release_delay_cancel_focused_ptt_immediately() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    f9_key(&mut rt, true, false);
    f9_key(&mut rt, false, false);
    // Window loses focus while the SDK release delay would still be running.
    rt.update(|shell, tx| shell.window_focus(false, tx));
    rt.frame(FRAME_S);
    assert_eq!(
        pushes(&mut inbox),
        [
            PushToTalkInput::Pressed(source(0)),
            PushToTalkInput::Released(source(0)),
            PushToTalkInput::Lost(source(0)),
        ]
    );

    // Same when hiding the window to tray during a pending release delay.
    rt.update(|shell, tx| shell.window_focus(true, tx));
    f9_key(&mut rt, true, false);
    f9_key(&mut rt, false, false);
    rt.update(|shell, tx| shell.window_visibility(false, tx));
    rt.frame(FRAME_S);
    assert_eq!(
        pushes(&mut inbox),
        [
            PushToTalkInput::Pressed(source(0)),
            PushToTalkInput::Released(source(0)),
            PushToTalkInput::Lost(source(0)),
        ]
    );
}

#[test]
fn shortcuts_sheet_lists_ctrl_shift_m_and_h() {
    let (mut rt, _inbox) = in_call(InputMode::VoiceActivity, None);
    rt.update(Shell::toggle_shortcuts);
    rt.frame(FRAME_S);
    let tree = super::tree(&rt);
    assert!(tree.contains(crate::strings::shortcuts_calls()), "{tree}");
    assert!(
        tree.contains(crate::strings::settings_shortcut_mic()),
        "{tree}"
    );
    assert!(
        tree.contains(crate::strings::settings_shortcut_sound()),
        "{tree}"
    );
}
