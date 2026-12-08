//! How the push-to-talk key reaches the call wherever the keyboard is: through dialogs opened,
//! replaced or closed while it is held, focus moving, modifiers changing under it, and an input
//! method composing in a dialog's field. Each press and release counts once, and typing and
//! composing in the field are untouched.

use papo_sdk::InputMode;
use rune::{Ime, Key, KeyEvent, Modifier, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use tokio::sync::mpsc::UnboundedReceiver;

use super::call_keys::{f9, f9_key, in_call, pushes, source};
use super::composer::channel_id;
use super::navigation::click;
use super::{FRAME_S, Shell};
use crate::call::PushToTalkInput;
use crate::call::control::Command;
use crate::channel_pane::channel_key;
use crate::composer::COMPOSER_KEY;
use crate::push_to_talk_key::PushToTalkKey;

fn pressed_then_released() -> [PushToTalkInput; 2] {
    [
        PushToTalkInput::Pressed(source(0)),
        PushToTalkInput::Released(source(0)),
    ]
}

/// Ctrl+K's field opens, with the keyboard in it.
fn open_jump(rt: &mut Runtime<Shell>) {
    rt.update(Shell::toggle_jump);
    rt.frame(FRAME_S);
    assert!(rt.state.jump.is_some());
}

fn jump_text(rt: &Runtime<Shell>) -> String {
    rt.state
        .jump
        .as_ref()
        .map(|jump| jump.edit.text.clone())
        .unwrap_or_default()
}

fn ime(rt: &mut Runtime<Shell>, event: Ime) {
    rt.ime(event);
    rt.frame(FRAME_S);
}

fn preedit(text: &str) -> Ime {
    Ime::Preedit(text.to_owned(), Some((0, text.len())), Vec::new())
}

/// The input method confirms `text`, clearing its preedit first as winit reports it.
fn commit(rt: &mut Runtime<Shell>, text: &str) {
    ime(rt, preedit(""));
    ime(rt, Ime::Commit(text.to_owned()));
}

/// The left Shift key goes down or comes up.
fn shift(rt: &mut Runtime<Shell>, pressed: bool) {
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::ShiftLeft,
            mods: Mods {
                shift: pressed,
                ..Mods::default()
            },
            pressed,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        KeyEvent {
            key: Key::Modifier {
                modifier: Modifier::ShiftLeft,
                pressed,
            },
            mods: Mods::default(),
        },
        None,
    );
    rt.frame(FRAME_S);
}

/// A key that types `letter`, pressed and let go.
fn type_letter(rt: &mut Runtime<Shell>, physical: PhysicalKeyCode, letter: char) {
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: physical,
                mods: Mods::default(),
                pressed,
                repeat: false,
                text: pressed.then(|| letter.to_string()),
                consumed_mods: Mods::default(),
            },
            KeyEvent {
                key: Key::Text(letter.to_string()),
                mods: Mods::default(),
            },
            pressed.then_some(letter),
        );
        rt.frame(FRAME_S);
    }
}

#[test]
fn a_held_key_comes_up_once_after_its_dialog_is_replaced_and_closed() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    rt.update(Shell::toggle_shortcuts);
    rt.frame(FRAME_S);
    f9_key(&mut rt, true, false);
    // The sheet goes and Ctrl+K's field takes its place, the keyboard in it.
    rt.update(Shell::toggle_shortcuts);
    rt.frame(FRAME_S);
    open_jump(&mut rt);
    f9_key(&mut rt, false, false);
    assert_eq!(pushes(&mut inbox), pressed_then_released());
    // Pressed in the field, let go after it closed.
    f9_key(&mut rt, true, false);
    rt.update(|shell, _tx| shell.close_jump());
    rt.frame(FRAME_S);
    f9_key(&mut rt, false, false);
    assert_eq!(pushes(&mut inbox), pressed_then_released());
}

#[test]
fn a_held_key_comes_up_once_after_the_focus_moves() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    f9_key(&mut rt, true, false);
    rt.update(|_, tx| tx.focus(COMPOSER_KEY, true));
    rt.frame(FRAME_S);
    f9_key(&mut rt, false, false);
    assert_eq!(pushes(&mut inbox), pressed_then_released());
}

#[test]
fn modifiers_changing_under_a_held_key_let_it_go_once() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    f9_key(&mut rt, true, false);
    shift(&mut rt, true);
    // F9 comes up with Shift still held.
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::F9,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
            pressed: false,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        KeyEvent {
            key: Key::Function(9),
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        },
        None,
    );
    rt.frame(FRAME_S);
    shift(&mut rt, false);
    assert_eq!(pushes(&mut inbox), pressed_then_released());
}

/// Whether Ctrl+K's field has an input method composition open, and what it shows.
fn jump_preedit(rt: &Runtime<Shell>) -> Option<String> {
    let jump = rt.state.jump.as_ref()?;
    jump.edit.preedit().map(|(text, _)| text.to_owned())
}

/// Whether the composer has an input method composition open, and what it shows.
fn composer_preedit(rt: &Runtime<Shell>) -> Option<String> {
    let (_, draft) = rt.state.composer.shown()?;
    draft.edit.preedit().map(|(text, _)| text.to_owned())
}

/// In the call with `key` bound, back in #general: a text channel, so a composition there
/// stays open across the shell's updates while the call goes on.
fn in_call_in_general(key: PushToTalkKey) -> (Runtime<Shell>, UnboundedReceiver<Command>) {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(key));
    click(&mut rt, &channel_key(&channel_id(1)));
    assert_eq!(pushes(&mut inbox), []);
    (rt, inbox)
}

#[test]
fn a_held_key_s_release_survives_a_dialog_field_s_input_method_events() {
    let (mut rt, mut inbox) = in_call_in_general(f9());
    open_jump(&mut rt);
    f9_key(&mut rt, true, false);
    ime(&mut rt, preedit("かん"));
    f9_key(&mut rt, false, false);
    assert_eq!(pushes(&mut inbox), pressed_then_released());
    assert_eq!(
        jump_preedit(&rt).as_deref(),
        Some("かん"),
        "still composing"
    );
    commit(&mut rt, "漢");
    assert!(jump_text(&rt).ends_with('漢'), "{}", jump_text(&rt));
}

/// Alt+Home: a chord Papo takes as the push-to-talk key whose key a field also edits with.
fn alt_home() -> PushToTalkKey {
    PushToTalkKey::offered(
        &KeyEvent {
            key: Key::Home,
            mods: alt(),
        },
        Some(PhysicalKeyCode::Home),
    )
    .unwrap()
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

/// Home goes down or comes up, with `mods` held.
fn home_key(rt: &mut Runtime<Shell>, mods: Mods, pressed: bool) {
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Home,
            mods,
            pressed,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        KeyEvent {
            key: Key::Home,
            mods,
        },
        None,
    );
    rt.frame(FRAME_S);
}

/// The push-to-talk key `key` goes down or comes up: F9, or Alt+Home.
fn bound_key(rt: &mut Runtime<Shell>, key: &PushToTalkKey, pressed: bool) {
    if *key == f9() {
        f9_key(rt, pressed, false);
    } else {
        home_key(rt, alt(), pressed);
    }
}

/// Where Ctrl+K's field has its caret or selection.
fn jump_range(rt: &Runtime<Shell>) -> (usize, usize) {
    rt.state
        .jump
        .as_ref()
        .map(|jump| jump.edit.range())
        .unwrap_or_default()
}

#[test]
fn an_editor_key_chord_pushes_to_talk_from_a_field_without_moving_its_caret() {
    let (mut rt, mut inbox) = in_call_in_general(alt_home());
    open_jump(&mut rt);
    type_letter(&mut rt, PhysicalKeyCode::KeyA, 'a');
    let caret = jump_range(&rt);
    home_key(&mut rt, alt(), true);
    home_key(&mut rt, alt(), false);
    assert_eq!(pushes(&mut inbox), pressed_then_released());
    assert_eq!(jump_range(&rt), caret, "Home never reached the field");
    // Plain Home is still the field's.
    home_key(&mut rt, Mods::default(), true);
    home_key(&mut rt, Mods::default(), false);
    assert_eq!(jump_range(&rt), (0, 0), "Home moved the caret to the start");
    assert_eq!(pushes(&mut inbox), []);
}

#[test]
fn the_key_pressed_while_a_dialog_field_composes_pushes_to_talk_and_the_composition_stays() {
    // F9 the field never edits with, and Alt+Home, whose Home it does.
    for key in [f9(), alt_home()] {
        let (mut rt, mut inbox) = in_call_in_general(key.clone());
        open_jump(&mut rt);
        ime(&mut rt, preedit("に"));
        // Rune skips the window's capture while a field composes.
        assert_eq!(jump_preedit(&rt).as_deref(), Some("に"));
        bound_key(&mut rt, &key, true);
        assert_eq!(
            pushes(&mut inbox),
            [PushToTalkInput::Pressed(source(0))],
            "{key:?}"
        );
        assert_eq!(jump_preedit(&rt).as_deref(), Some("に"), "{key:?}");
        bound_key(&mut rt, &key, false);
        assert_eq!(
            pushes(&mut inbox),
            [PushToTalkInput::Released(source(0))],
            "{key:?}"
        );
        assert_eq!(jump_preedit(&rt).as_deref(), Some("に"), "{key:?}");
        commit(&mut rt, "二");
        assert_eq!(jump_text(&rt), "二", "{key:?}");
    }
}

#[test]
fn the_key_pressed_while_the_composer_composes_pushes_to_talk_and_the_composition_stays() {
    for key in [f9(), alt_home()] {
        let (mut rt, mut inbox) = in_call_in_general(key.clone());
        rt.update(|_, tx| tx.focus(COMPOSER_KEY, true));
        rt.frame(FRAME_S);
        ime(&mut rt, preedit("に"));
        assert_eq!(composer_preedit(&rt).as_deref(), Some("に"));
        bound_key(&mut rt, &key, true);
        bound_key(&mut rt, &key, false);
        assert_eq!(pushes(&mut inbox), pressed_then_released(), "{key:?}");
        assert_eq!(composer_preedit(&rt).as_deref(), Some("に"), "{key:?}");
        commit(&mut rt, "二");
        assert_eq!(super::composer::field(&rt), "二", "{key:?}");
    }
}

/// Types into Ctrl+K's field, composes and cancels, types again: what the field holds then.
fn typed_in_jump(mode: InputMode) -> (String, Vec<PushToTalkInput>) {
    let (mut rt, mut inbox) = in_call(mode, Some(f9()));
    open_jump(&mut rt);
    type_letter(&mut rt, PhysicalKeyCode::KeyA, 'a');
    ime(&mut rt, preedit("か"));
    // An empty preedit ends the composition.
    ime(&mut rt, preedit(""));
    type_letter(&mut rt, PhysicalKeyCode::KeyB, 'b');
    commit(&mut rt, "漢");
    (jump_text(&rt), pushes(&mut inbox))
}

#[test]
fn typing_and_composing_in_a_field_are_the_field_s_while_the_key_is_armed() {
    let (armed, pushed) = typed_in_jump(InputMode::PushToTalk);
    let (unarmed, _) = typed_in_jump(InputMode::VoiceActivity);
    assert_eq!(armed, unarmed);
    assert!(armed.starts_with('a') && armed.ends_with("b漢"), "{armed}");
    assert_eq!(pushed, []);
}

#[test]
fn changing_the_input_mode_mid_hold_loses_the_key_and_its_release_sends_nothing() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    f9_key(&mut rt, true, false);
    rt.update(|shell, tx| {
        shell.settings_change(
            crate::settings::Change::InputMode(InputMode::VoiceActivity),
            tx,
        );
    });
    rt.frame(FRAME_S);
    f9_key(&mut rt, false, false);
    assert_eq!(
        pushes(&mut inbox),
        [
            PushToTalkInput::Pressed(source(0)),
            PushToTalkInput::Lost(source(0)),
        ]
    );
}
