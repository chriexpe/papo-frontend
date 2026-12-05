//! The strings of Voice and video (`docs/design.md` §17.9), the devices menus and the call's
//! device notices (§17.6). The catalog entries are the `settings.*` rows' and `call.*`.

use super::{I18N, Key, catalog};

/// The Voice and video page.
pub(crate) fn settings_voice() -> &'static str {
    text!("settings.voice")
}

/// Its nav row's line.
pub(crate) fn settings_voice_summary() -> &'static str {
    text!("settings.voice_summary")
}

/// Microphone: its group, its row and its devices menu's head.
pub(crate) fn settings_microphone() -> &'static str {
    text!("settings.microphone")
}

/// Speaker: its group, its row and its devices menu's head.
pub(crate) fn settings_speaker() -> &'static str {
    text!("settings.speaker")
}

pub(crate) fn settings_input_volume() -> &'static str {
    text!("settings.input_volume")
}

pub(crate) fn settings_output_volume() -> &'static str {
    text!("settings.output_volume")
}

pub(crate) fn settings_output_volume_sub() -> &'static str {
    text!("settings.output_volume_sub")
}

/// Level, the meter, and its line.
pub(crate) fn settings_level() -> &'static str {
    text!("settings.level")
}

pub(crate) fn settings_level_sub() -> &'static str {
    text!("settings.level_sub")
}

/// Test microphone, and Stop the test while it runs.
pub(crate) fn settings_test_mic() -> &'static str {
    text!("settings.test_mic")
}

pub(crate) fn settings_stop_test() -> &'static str {
    text!("settings.stop_test")
}

pub(crate) fn settings_noise() -> &'static str {
    text!("settings.noise")
}

pub(crate) fn settings_noise_level() -> &'static str {
    text!("settings.noise_level")
}

pub(crate) fn settings_noise_level_low() -> &'static str {
    text!("settings.noise_level_low")
}

pub(crate) fn settings_noise_level_moderate() -> &'static str {
    text!("settings.noise_level_moderate")
}

pub(crate) fn settings_noise_level_high() -> &'static str {
    text!("settings.noise_level_high")
}

pub(crate) fn settings_noise_level_very_high() -> &'static str {
    text!("settings.noise_level_very_high")
}

pub(crate) fn settings_echo() -> &'static str {
    text!("settings.echo")
}

pub(crate) fn settings_test_sound() -> &'static str {
    text!("settings.test_sound")
}

/// The Calls group.
pub(crate) fn settings_group_calls() -> &'static str {
    text!("settings.group_calls")
}

/// Call controls, its line and its two places.
pub(crate) fn settings_call_controls() -> &'static str {
    text!("settings.call_controls")
}

pub(crate) fn settings_call_controls_sub() -> &'static str {
    text!("settings.call_controls_sub")
}

pub(crate) fn settings_call_controls_floating() -> &'static str {
    text!("settings.call_controls_floating")
}

pub(crate) fn settings_call_controls_account() -> &'static str {
    text!("settings.call_controls_account")
}

/// Join with the microphone off, and its line.
pub(crate) fn settings_join_muted() -> &'static str {
    text!("settings.join_muted")
}

pub(crate) fn settings_join_muted_sub() -> &'static str {
    text!("settings.join_muted_sub")
}

/// A device row's and menu's System default.
pub(crate) fn settings_system_default() -> &'static str {
    text!("settings.system_default")
}

/// Under a chosen device that isn't connected.
pub(crate) fn settings_device_missing() -> &'static str {
    text!("settings.device_missing")
}

/// The stage's ⌄ beside the microphone, spoken.
pub(crate) fn call_devices() -> &'static str {
    text!("call.devices")
}

/// The devices menu's last item.
pub(crate) fn call_devices_settings() -> &'static str {
    text!("call.devices_settings")
}

/// The notice when no microphone could be opened.
pub(crate) fn call_no_mic() -> &'static str {
    text!("call.no_mic")
}

/// The notice when noise suppression and echo cancellation failed for the call.
pub(crate) fn call_processing_off() -> &'static str {
    text!("call.processing_off")
}

/// The notice when automatic speech detection failed and fell back to continuous transmission.
pub(crate) fn call_speech_detection_off() -> &'static str {
    text!("call.speech_detection_off")
}

/// Under Microphone and Speaker when the devices can't be listed here.
pub(crate) fn settings_devices_unavailable() -> &'static str {
    text!("settings.devices_unavailable")
}

/// The notice when `device`, chosen for calls, went away during the call.
pub(crate) fn call_device_gone(device: &str) -> String {
    template!("call.device_gone", "device" => device)
}

/// The notice when `device`, chosen for calls, wasn't there to use.
pub(crate) fn call_device_missing(device: &str) -> String {
    template!("call.device_missing", "device" => device)
}

/// Voice and video › Leaving the call's channel.
pub(crate) fn settings_leaving_call() -> &'static str {
    text!("settings.leaving_call")
}

pub(crate) fn settings_leaving_call_sub() -> &'static str {
    text!("settings.leaving_call_sub")
}

pub(crate) fn settings_leaving_call_pill() -> &'static str {
    text!("settings.leaving_call_pill")
}

pub(crate) fn settings_leaving_call_pip() -> &'static str {
    text!("settings.leaving_call_pip")
}

pub(crate) fn settings_leaving_call_here() -> &'static str {
    text!("settings.leaving_call_here")
}
