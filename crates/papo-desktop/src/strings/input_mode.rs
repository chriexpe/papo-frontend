//! The strings of Voice and video's Input mode (`docs/design.md` §17.9): voice activity and its
//! sensitivity, push to talk with its key and release delay, and the names of modifier keys a
//! push-to-talk key can be. The catalog entries are `settings.*` and `key.*`.

use super::{I18N, Key, catalog};
use rune::Modifier;

/// Input mode, and its two choices.
pub(crate) fn settings_input_mode() -> &'static str {
    text!("settings.input_mode")
}

pub(crate) fn settings_input_voice_activity() -> &'static str {
    text!("settings.input_voice_activity")
}

pub(crate) fn settings_input_push_to_talk() -> &'static str {
    text!("settings.input_push_to_talk")
}

/// Automatic sensitivity, and its line.
pub(crate) fn settings_auto_sensitivity() -> &'static str {
    text!("settings.auto_sens")
}

pub(crate) fn settings_auto_sensitivity_sub() -> &'static str {
    text!("settings.auto_sens_sub")
}

/// Automatic sensitivity's line when this system has no working speech detector.
pub(crate) fn settings_auto_sensitivity_unavailable() -> &'static str {
    text!("settings.auto_sens_unavailable")
}

/// Sensitivity, its line, and its value: a level in dB ("−52 dB").
pub(crate) fn settings_sensitivity() -> &'static str {
    text!("settings.sensitivity")
}

pub(crate) fn settings_sensitivity_sub() -> &'static str {
    text!("settings.sensitivity_sub")
}

pub(crate) fn settings_sensitivity_value(dbov: i8) -> String {
    // A true minus sign, as the design writes levels.
    let shown = if dbov < 0 {
        format!("\u{2212}{}", dbov.unsigned_abs())
    } else {
        dbov.to_string()
    };
    template!("settings.sensitivity_value", "dbov" => shown.as_str())
}

/// Push to talk key, its line where only Papo hears it, and its value while none is set.
pub(crate) fn settings_ptt_key() -> &'static str {
    text!("settings.ptt_key")
}

pub(crate) fn settings_ptt_key_focus_sub() -> &'static str {
    text!("settings.ptt_key_focus_sub")
}

pub(crate) fn settings_ptt_key_unset() -> &'static str {
    text!("settings.ptt_key_unset")
}

/// The row while it waits for a key, and its line.
pub(crate) fn settings_ptt_key_listening() -> &'static str {
    text!("settings.ptt_key_listening")
}

pub(crate) fn settings_ptt_key_listening_sub() -> &'static str {
    text!("settings.ptt_key_listening_sub")
}

/// The row's line after a key that types was pressed.
pub(crate) fn settings_ptt_key_types() -> &'static str {
    text!("settings.ptt_key_types")
}

/// The row's line after one of Papo's own keys was pressed.
pub(crate) fn settings_ptt_key_papos() -> &'static str {
    text!("settings.ptt_key_papos")
}

/// The row's line after a key with no stable name was pressed.
pub(crate) fn settings_ptt_key_unnamed() -> &'static str {
    text!("settings.ptt_key_unnamed")
}

/// Release delay, its line, and its value in milliseconds.
pub(crate) fn settings_release_delay() -> &'static str {
    text!("settings.release_delay")
}

pub(crate) fn settings_release_delay_sub() -> &'static str {
    text!("settings.release_delay_sub")
}

pub(crate) fn settings_release_delay_value(ms: u16) -> String {
    template!("settings.release_delay_value", "ms" => ms.to_string().as_str())
}

/// A modifier key alone, as a push-to-talk key shows it.
pub(crate) fn modifier_key(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::ShiftLeft => text!("key.shift_left"),
        Modifier::ShiftRight => text!("key.shift_right"),
        Modifier::ControlLeft => text!("key.control_left"),
        Modifier::ControlRight => text!("key.control_right"),
        Modifier::AltLeft => text!("key.alt_left"),
        Modifier::AltRight => text!("key.alt_right"),
        Modifier::SuperLeft => text!("key.super_left"),
        Modifier::SuperRight => text!("key.super_right"),
        Modifier::Fn => text!("key.fn"),
        _ => "",
    }
}

/// Shortcuts anywhere: the group, its two rows (also how the desktop's dialog lists them), the
/// rows' line, a row's value while the desktop has no key, the line under the group, and the
/// line in its place on a desktop without the portal.
pub(crate) fn settings_shortcuts_anywhere() -> &'static str {
    text!("settings.shortcuts_anywhere")
}

pub(crate) fn settings_shortcut_mic() -> &'static str {
    text!("settings.shortcut_mic")
}

pub(crate) fn settings_shortcut_sound() -> &'static str {
    text!("settings.shortcut_sound")
}

pub(crate) fn settings_shortcut_anywhere_sub() -> &'static str {
    text!("settings.shortcut_anywhere_sub")
}

pub(crate) fn settings_shortcut_unset() -> &'static str {
    text!("settings.shortcut_unset")
}

pub(crate) fn settings_shortcuts_dialog() -> &'static str {
    text!("settings.shortcuts_dialog")
}

pub(crate) fn settings_shortcuts_unavailable() -> &'static str {
    text!("settings.shortcuts_unavailable")
}
