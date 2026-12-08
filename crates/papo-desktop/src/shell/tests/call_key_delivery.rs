//! How the push-to-talk key reaches the call wherever the keyboard is: through dialogs opened,
//! replaced or closed while it is held, focus moving, modifiers changing under it, and an input
//! method composing in a dialog's field. Each press and release counts once, and typing and
//! composing in the field are untouched.

use papo_sdk::InputMode;
use rune::{Ime, Key, KeyEvent, Modifier, Mods, PhysicalInput, PhysicalKeyCode, Runtime};

use super::call_keys::{f9, f9_key, in_call, pushes, source};
use super::{FRAME_S, Shell};
use crate::call::PushToTalkInput;
use crate::composer::COMPOSER_KEY;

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

fn composing(rt: &Runtime<Shell>) -> bool {
    rt.state
        .jump
        .as_ref()
        .is_some_and(|jump| jump.edit.preedit().is_some())
}

#[test]
fn a_held_key_s_release_survives_a_dialog_field_s_input_method_events() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    open_jump(&mut rt);
    f9_key(&mut rt, true, false);
    // Headless, a preedit sent while push to talk transmits lands as text at once (the shell's
    // doing, not the keys' routing), so this proves the release survives the input method's
    // events; Rune's own tests hold a composition open across such a release.
    ime(&mut rt, preedit("かん"));
    f9_key(&mut rt, false, false);
    assert_eq!(pushes(&mut inbox), pressed_then_released());
    commit(&mut rt, "漢");
    assert!(jump_text(&rt).ends_with('漢'), "{}", jump_text(&rt));
}

#[test]
fn a_key_pressed_while_a_dialog_field_composes_pushes_to_talk() {
    let (mut rt, mut inbox) = in_call(InputMode::PushToTalk, Some(f9()));
    open_jump(&mut rt);
    ime(&mut rt, preedit("に"));
    // Rune skips the window's capture while a field composes.
    assert!(composing(&rt));
    f9_key(&mut rt, true, false);
    assert_eq!(pushes(&mut inbox), [PushToTalkInput::Pressed(source(0))]);
    f9_key(&mut rt, false, false);
    assert_eq!(pushes(&mut inbox), [PushToTalkInput::Released(source(0))]);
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
