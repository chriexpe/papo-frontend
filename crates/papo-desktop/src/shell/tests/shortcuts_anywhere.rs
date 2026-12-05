//! Shortcuts anywhere in the shell, headless (`docs/design.md` §17.9, §17.10): what the desktop's
//! shortcuts do to the call, push to talk's one path where the desktop binds it, a held shortcut
//! kept through the window losing the keyboard and lost with the registration, and the rows the
//! page shows with and without the portal. The portal itself is `global_shortcuts`' tests'.

use papo_sdk::{InputMode, PushToTalkSource};
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use tokio::sync::mpsc;

use super::calls::sent;
use super::{FRAME_S, Shell};
use crate::call::control::Command;
use crate::call::{Control, PushToTalkInput};
use crate::global_shortcuts::{Shortcut, Signal, Triggers};
use crate::push_to_talk_key::PushToTalkKey;
use crate::settings::{PageId, RowId};

/// The global source of registration `registration`.
fn global(registration: u64) -> PushToTalkSource {
    PushToTalkSource::from_raw((1 << 63) | registration)
}

/// In a call in push to talk with F9 as Papo's own key, and a registration running with the
/// desktop's push to talk bound to Meta+Space.
fn registered() -> (Runtime<Shell>, mpsc::UnboundedReceiver<Command>) {
    let (mut rt, mut inbox) = super::calls::with_room(&[2, 3], &[]);
    super::calls::open_hangout(&mut rt);
    super::calls::post_call(
        &mut rt,
        7,
        papo_sdk::CallPhase::Connected,
        papo_sdk::LocalAudio::Live,
    );
    rt.update(|shell, tx| {
        let mut next = shell.voice_settings().clone();
        next.input.input.mode = InputMode::PushToTalk;
        next.input.key = PushToTalkKey::of_saved("f9");
        shell.set_voice(next, None, tx);
        shell.shortcuts_anywhere_probed(true);
        let (registration, _) = shell.anywhere.state.starts();
        let keys = Triggers::default().with(Shortcut::PushToTalk, "Meta+Space");
        shell.shortcuts_anywhere_ready(registration, keys, true, tx);
    });
    rt.frame(FRAME_S);
    rt.update(|shell, _tx| {
        assert!(
            shell.voice_settings().input.shortcuts_set,
            "the desktop has keys: registered at launch from now on"
        );
    });
    sent(&mut inbox);
    (rt, inbox)
}

fn desktop_says(rt: &mut Runtime<Shell>, signal: Signal) {
    rt.update(move |shell, tx| {
        let registration = shell.anywhere.state.registration();
        shell.shortcuts_anywhere_signal(registration, signal, tx);
    });
    rt.frame(FRAME_S);
}

fn controls(inbox: &mut mpsc::UnboundedReceiver<Command>) -> Vec<Control> {
    sent(inbox)
        .into_iter()
        .filter_map(|command| match command {
            Command::Control { control, .. } => Some(control),
            _ => None,
        })
        .collect()
}

#[test]
fn the_desktop_s_push_to_talk_is_the_one_path_and_outlives_the_window_s_keyboard() {
    let (mut rt, mut inbox) = registered();
    // Papo's own key waits while the desktop binds push to talk.
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::F9,
            mods: Mods::default(),
            pressed: true,
            repeat: false,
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
    desktop_says(&mut rt, Signal::Activated(Shortcut::PushToTalk));
    rt.update(|shell, tx| shell.window_focus(false, tx));
    desktop_says(&mut rt, Signal::Deactivated(Shortcut::PushToTalk));
    assert_eq!(
        controls(&mut inbox),
        [
            Control::PushToTalk(PushToTalkInput::Pressed(global(1))),
            Control::PushToTalk(PushToTalkInput::Released(global(1))),
        ]
    );
}

#[test]
fn the_registration_ending_loses_a_held_shortcut_at_once() {
    let (mut rt, mut inbox) = registered();
    desktop_says(&mut rt, Signal::Activated(Shortcut::PushToTalk));
    desktop_says(&mut rt, Signal::Closed);
    desktop_says(&mut rt, Signal::Deactivated(Shortcut::PushToTalk));
    assert_eq!(
        controls(&mut inbox),
        [
            Control::PushToTalk(PushToTalkInput::Pressed(global(1))),
            Control::PushToTalk(PushToTalkInput::Lost(global(1))),
        ]
    );
}

#[test]
fn the_microphone_s_and_the_sound_s_shortcuts_work_the_call_s_buttons() {
    let (mut rt, mut inbox) = registered();
    desktop_says(&mut rt, Signal::Activated(Shortcut::Microphone));
    desktop_says(&mut rt, Signal::Deactivated(Shortcut::Microphone));
    desktop_says(&mut rt, Signal::Activated(Shortcut::Sound));
    assert_eq!(
        controls(&mut inbox),
        [Control::Mute(true), Control::SoundOff(true)]
    );
}

#[test]
fn the_page_shows_the_desktop_s_keys_or_the_line_for_a_desktop_without_the_portal() {
    let (mut rt, _inbox) = registered();
    rt.update(|shell, tx| {
        shell.open_voice_settings(tx);
        shell.settings_page(PageId::Voice, tx);
    });
    rt.frame(FRAME_S);
    let tree = super::tree(&rt);
    assert!(
        tree.contains("Meta+Space"),
        "push to talk's key, the desktop's"
    );
    assert!(tree.contains(crate::strings::settings_shortcut_mic()));
    assert!(tree.contains(crate::strings::settings_shortcut_unset()));
    assert!(rt.find(&RowId::ShortcutSound.key()).is_some());

    rt.update(|shell, tx| {
        shell.shortcuts_anywhere_probed(false);
        let registration = shell.anywhere.state.registration();
        shell.shortcuts_anywhere_signal(registration, Signal::Closed, tx);
    });
    rt.frame(FRAME_S);
    let tree = super::tree(&rt);
    assert!(rt.find(&RowId::ShortcutSound.key()).is_none());
    assert!(tree.contains("This desktop doesn"), "{tree}");
}

#[test]
fn binding_global_ptt_cancels_active_or_releasing_focused_ptt() {
    let (mut rt, mut inbox) = super::calls::with_room(&[2, 3], &[]);
    super::calls::open_hangout(&mut rt);
    super::calls::post_call(
        &mut rt,
        7,
        papo_sdk::CallPhase::Connected,
        papo_sdk::LocalAudio::Live,
    );
    rt.update(|shell, tx| {
        let mut next = shell.voice_settings().clone();
        next.input.input.mode = InputMode::PushToTalk;
        next.input.key = PushToTalkKey::of_saved("f9");
        shell.set_voice(next, None, tx);
        shell.shortcuts_anywhere_probed(true);
    });
    rt.frame(FRAME_S);
    sent(&mut inbox);

    // Hold focused F9, then global PTT becomes bound.
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::F9,
            mods: Mods::default(),
            pressed: true,
            repeat: false,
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
    rt.update(|shell, tx| {
        let (registration, _) = shell.anywhere.state.starts();
        let keys = Triggers::default().with(Shortcut::PushToTalk, "Alt+F7");
        shell.shortcuts_anywhere_ready(registration, keys, true, tx);
    });
    rt.frame(FRAME_S);
    let ptt: Vec<_> = controls(&mut inbox)
        .into_iter()
        .filter(|control| matches!(control, Control::PushToTalk(_)))
        .collect();
    assert_eq!(
        ptt,
        [
            Control::PushToTalk(PushToTalkInput::Pressed(PushToTalkSource::from_raw(0))),
            Control::PushToTalk(PushToTalkInput::Lost(PushToTalkSource::from_raw(0))),
        ]
    );
}

#[test]
fn overlapping_global_and_focused_audio_toggles_fire_once_and_clearing_keys_clears_shortcuts_set() {
    let (mut rt, mut inbox) = registered();
    // Global mic toggle followed immediately by focused Ctrl+Shift+M: only one Mute toggle.
    desktop_says(&mut rt, Signal::Activated(Shortcut::Microphone));
    rt.key(KeyEvent {
        key: Key::Command('m'),
        mods: Mods {
            ctrl: true,
            cmd: true,
            shift: true,
            ..Mods::default()
        },
    });
    rt.frame(FRAME_S);
    assert_eq!(controls(&mut inbox), [Control::Mute(true)]);

    // Two rapid focused Ctrl+Shift+H presses (same origin): both fire.
    let chord_h = KeyEvent {
        key: Key::Command('h'),
        mods: Mods {
            ctrl: true,
            cmd: true,
            shift: true,
            ..Mods::default()
        },
    };
    rt.key(chord_h.clone());
    rt.frame(FRAME_S);
    rt.key(chord_h);
    rt.frame(FRAME_S);
    assert_eq!(
        controls(&mut inbox),
        [Control::SoundOff(true), Control::SoundOff(true)]
    );

    // Clearing all global keys clears `shortcuts_set` so launch won't re-bind unnecessarily.
    desktop_says(&mut rt, Signal::Changed(Triggers::default()));
    rt.update(|shell, _tx| {
        assert!(!shell.voice_settings().input.shortcuts_set);
    });
}
