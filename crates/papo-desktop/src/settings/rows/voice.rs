//! The Voice and video page (`docs/design.md` §17.9): the preview of what others see with Test
//! camera at its top; Microphone (the device, Input volume, Level with Test microphone and the
//! sensitivity's mark, Input mode with voice activity's Automatic sensitivity and Sensitivity or
//! push to talk's key and Release delay, then Noise suppression and Echo cancellation where
//! `papo-call` runs them); Speaker (the device, Output volume, Play a test sound); Camera (the
//! device); Calls (Call controls, Join with the microphone off).
//!
//! Left out, never greyed: Join and leave sounds, whose sound is undecided (§17 Open).
//!
//! Where the devices can't be listed, Microphone and Speaker show the system default calls use
//! and say why. Owns these rows; the settings are `voice_settings`', the devices
//! `call_devices`'.

use papo_sdk::{AudioDeviceKind, InputMode, MAX_RELEASE_DELAY_MS};

use super::{Context, Group, Kind, Row, Slider, Track};
use crate::call_keys::Listening;
use crate::settings::RowId;
use crate::strings;
use crate::voice_settings::{CallControls, ChosenDevice, LeavingShows, VoiceSettings};

/// What the page shows that its settings don't hold.
#[derive(Clone, Debug)]
pub(crate) struct VoiceFacts<'a> {
    /// The settings drawn: a volume's drag while one runs, else the saved ones.
    pub(crate) settings: &'a VoiceSettings,
    /// Whether the device tests can run (the devices are listed): until then Test microphone
    /// and Play a test sound are left out.
    pub(crate) tests_ready: bool,
    /// The devices can't be listed here: calls use the system's, and the rows say so.
    pub(crate) devices_unavailable: bool,
    /// Whether `papo-call` can run noise suppression and echo cancellation here.
    pub(crate) processing_available: bool,
    pub(crate) meter: Meter,
    /// Test camera, as the preview shows it.
    pub(crate) camera: CameraPreview,
    /// Whether the Push to talk key row waits for a key.
    pub(crate) listening: Listening,
}

/// The preview of what others see (§17.9): your camera only while Test camera runs.
#[derive(Clone, Debug, Default)]
pub(crate) struct CameraPreview {
    /// Test camera runs.
    pub(crate) testing: bool,
    /// The camera's picture and its shape (as a tile takes it), while the test's presenter
    /// has one: drawn as others see it.
    pub(crate) picture: Option<(rune::NativeSurface, f32)>,
    /// Whose avatar stands in for the picture.
    pub(crate) name: String,
}

/// Test microphone, as the Level row shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Meter {
    /// Not testing: the microphone is closed.
    #[default]
    Off,
    /// Testing: what the microphone sends, in dBov, while a level is heard.
    Testing { level_dbov: Option<i8> },
}

/// The highest volume, as the sliders hold it (1.0 is 100 %).
const VOLUME_MAX: f32 = 2.0;
/// A volume slider's step: 5 %.
const VOLUME_STEP: f32 = 0.05;
/// Sensitivity's range on its slider, in dBov: the Level meter's, so the mark sits on it.
const SENSITIVITY_FLOOR_DBOV: f32 = -60.0;
/// Release delay's step on its slider, in milliseconds.
const RELEASE_DELAY_STEP_MS: f32 = 10.0;

pub(super) fn voice(cx: &Context<'_>) -> Vec<Group> {
    let voice = &cx.voice;
    let settings = voice.settings;
    let mut microphone = vec![
        device_row(
            RowId::Microphone,
            settings.microphone.as_ref(),
            voice.devices_unavailable,
        ),
        volume_row(
            RowId::InputVolume,
            strings::settings_input_volume(),
            None,
            settings.input_percent,
        ),
    ];
    let input = settings.input.input;
    let mark = (input.mode == InputMode::VoiceActivity && !input.automatic_sensitivity)
        .then_some(input.sensitivity_dbov);
    if voice.tests_ready {
        microphone.push(Row {
            id: RowId::MicLevel,
            title: strings::settings_level().to_owned(),
            sub: Some(strings::settings_level_sub().to_owned()),
            kind: Kind::Meter(voice.meter, mark),
        });
    }
    microphone.extend(input_rows(voice));
    if voice.processing_available {
        microphone.push(switch_row(
            RowId::NoiseSuppression,
            strings::settings_noise(),
            None,
            settings.noise_suppression,
        ));
        microphone.push(switch_row(
            RowId::EchoCancellation,
            strings::settings_echo(),
            None,
            settings.echo_cancellation,
        ));
    }
    let mut speaker = vec![
        device_row(
            RowId::Speaker,
            settings.speaker.as_ref(),
            voice.devices_unavailable,
        ),
        volume_row(
            RowId::OutputVolume,
            strings::settings_output_volume(),
            Some(strings::settings_output_volume_sub()),
            settings.output_percent,
        ),
    ];
    if voice.tests_ready {
        speaker.push(Row {
            id: RowId::TestSound,
            title: strings::settings_test_sound().to_owned(),
            sub: None,
            kind: Kind::Action,
        });
    }
    vec![
        preview_group(voice),
        Group {
            title: Some(strings::settings_microphone().to_owned()),
            rows: microphone,
        },
        Group {
            title: Some(strings::settings_speaker().to_owned()),
            rows: speaker,
        },
        camera_group(settings),
        Group {
            title: Some(strings::settings_group_calls().to_owned()),
            rows: vec![Row {
                id: RowId::CallControls,
                title: strings::settings_call_controls().to_owned(),
                sub: Some(strings::settings_call_controls_sub().to_owned()),
                kind: Kind::Choice(call_controls_name(settings.controls).to_owned()),
            }]
            .into_iter()
            // Above your account there is no floating pill to hang anything under.
            .chain((settings.controls == CallControls::Floating).then(|| Row {
                id: RowId::LeavingCall,
                title: strings::settings_leaving_call().to_owned(),
                sub: Some(strings::settings_leaving_call_sub().to_owned()),
                kind: Kind::Choice(leaving_name(settings.leaving).to_owned()),
            }))
            .chain([switch_row(
                RowId::JoinMicOff,
                strings::settings_join_muted(),
                Some(strings::settings_join_muted_sub()),
                settings.join_mic_off,
            )])
            .collect(),
        },
    ]
}

/// Input mode, then voice activity's sensitivity or push to talk's key and delay.
fn input_rows(voice: &VoiceFacts<'_>) -> Vec<Row> {
    let prefs = &voice.settings.input;
    let input = prefs.input;
    let mut rows = vec![Row {
        id: RowId::InputMode,
        title: strings::settings_input_mode().to_owned(),
        sub: None,
        kind: Kind::Choice(input_mode_name(input.mode).to_owned()),
    }];
    if input.mode == InputMode::PushToTalk {
        let (value, sub) = match voice.listening {
            Listening::Off => (
                prefs.key.as_ref().map_or_else(
                    || strings::settings_ptt_key_unset().to_owned(),
                    crate::push_to_talk_key::PushToTalkKey::label,
                ),
                strings::settings_ptt_key_focus_sub(),
            ),
            Listening::Waiting => (
                strings::settings_ptt_key_listening().to_owned(),
                strings::settings_ptt_key_listening_sub(),
            ),
            Listening::Refused => (
                strings::settings_ptt_key_listening().to_owned(),
                strings::settings_ptt_key_types(),
            ),
        };
        rows.push(Row {
            id: RowId::PushToTalkKey,
            title: strings::settings_ptt_key().to_owned(),
            sub: Some(sub.to_owned()),
            kind: Kind::Key {
                value,
                listening: voice.listening != Listening::Off,
            },
        });
        rows.push(Row {
            id: RowId::ReleaseDelay,
            title: strings::settings_release_delay().to_owned(),
            sub: Some(strings::settings_release_delay_sub().to_owned()),
            kind: Kind::Slider(Slider {
                value: f32::from(input.release_delay_ms),
                min: 0.0,
                max: f32::from(MAX_RELEASE_DELAY_MS),
                step: RELEASE_DELAY_STEP_MS,
                track: Track::Plain,
                says_sub: true,
            }),
        });
        return rows;
    }
    rows.push(switch_row(
        RowId::AutoSensitivity,
        strings::settings_auto_sensitivity(),
        Some(strings::settings_auto_sensitivity_sub()),
        input.automatic_sensitivity,
    ));
    if !input.automatic_sensitivity {
        rows.push(Row {
            id: RowId::Sensitivity,
            title: strings::settings_sensitivity().to_owned(),
            sub: Some(strings::settings_sensitivity_sub().to_owned()),
            kind: Kind::Slider(Slider {
                value: f32::from(input.sensitivity_dbov),
                min: SENSITIVITY_FLOOR_DBOV,
                max: 0.0,
                step: 1.0,
                track: Track::Plain,
                says_sub: true,
            }),
        });
    }
    rows
}

/// Input mode's choices as its row and menu name them.
pub(crate) fn input_mode_name(mode: InputMode) -> &'static str {
    match mode {
        InputMode::PushToTalk => strings::settings_input_push_to_talk(),
        _ => strings::settings_input_voice_activity(),
    }
}

/// Sensitivity's slider value as a level, in whole dBov within its range.
pub(crate) fn sensitivity_dbov(value: f32) -> i8 {
    let level = value.clamp(SENSITIVITY_FLOOR_DBOV, 0.0).round();
    #[expect(clippy::cast_possible_truncation, reason = "clamped to -60..=0 above")]
    let level = level as i8;
    level
}

/// Release delay's slider value in milliseconds, on its 10 ms steps.
pub(crate) fn release_delay_ms(value: f32) -> u16 {
    let steps = (value.clamp(0.0, f32::from(MAX_RELEASE_DELAY_MS)) / RELEASE_DELAY_STEP_MS).round();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=100 steps above"
    )]
    let steps = steps as u16;
    steps * 10
}

/// The page's top: the preview of what others see, with Test camera.
fn preview_group(voice: &VoiceFacts<'_>) -> Group {
    Group {
        title: None,
        rows: vec![Row {
            id: RowId::CameraPreview,
            title: strings::settings_camera_preview().to_owned(),
            sub: Some(strings::settings_camera_preview_sub().to_owned()),
            kind: Kind::CameraPreview(voice.camera.clone()),
        }],
    }
}

/// Camera: the camera calls and Test camera use.
fn camera_group(settings: &VoiceSettings) -> Group {
    Group {
        title: Some(strings::settings_camera().to_owned()),
        rows: vec![Row {
            id: RowId::Camera,
            title: strings::settings_camera().to_owned(),
            sub: None,
            kind: Kind::Choice(device_name(settings.camera.as_ref()).to_owned()),
        }],
    }
}

/// The Voice and video nav row's one line.
pub(crate) fn voice_summary() -> &'static str {
    strings::settings_voice_summary()
}

/// Call controls' choices as its row and menu name them.
pub(crate) fn call_controls_name(controls: CallControls) -> &'static str {
    match controls {
        CallControls::Floating => strings::settings_call_controls_floating(),
        CallControls::AboveAccount => strings::settings_call_controls_account(),
    }
}

/// Leaving the call's channel's choices as its row and menu name them.
pub(crate) fn leaving_name(leaving: LeavingShows) -> &'static str {
    match leaving {
        LeavingShows::Pill => strings::settings_leaving_call_pill(),
        LeavingShows::PictureInPicture => strings::settings_leaving_call_pip(),
        LeavingShows::Here => strings::settings_leaving_call_here(),
    }
}

/// A chosen device's name, or "System default".
pub(crate) fn device_name(chosen: Option<&ChosenDevice>) -> &str {
    chosen.map_or(strings::settings_system_default(), |chosen| {
        chosen.name.as_str()
    })
}

/// The kind of device a row chooses.
pub(crate) fn device_kind(row: RowId) -> Option<AudioDeviceKind> {
    match row {
        RowId::Microphone => Some(AudioDeviceKind::Microphone),
        RowId::Speaker => Some(AudioDeviceKind::Speaker),
        _ => None,
    }
}

/// A volume in percent as its slider holds it.
fn volume_value(percent: u16) -> f32 {
    f32::from(percent) / 100.0
}

/// A volume slider's value in percent, on its 5 % steps.
pub(crate) fn volume_percent(value: f32) -> u16 {
    let steps = (value.clamp(0.0, VOLUME_MAX) / VOLUME_STEP).round();
    // At most 40 steps of 5: the cast can't truncate.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=40 steps above"
    )]
    let steps = steps as u16;
    steps * 5
}

/// A device row: its menu with the chosen device; where the devices can't be listed, the
/// system default calls use, with the line that says why and no menu (the choice stays saved
/// for when they can).
fn device_row(id: RowId, chosen: Option<&ChosenDevice>, unavailable: bool) -> Row {
    let title = match id {
        RowId::Speaker => strings::settings_speaker(),
        _ => strings::settings_microphone(),
    };
    if unavailable {
        return Row {
            id,
            title: title.to_owned(),
            sub: Some(strings::settings_devices_unavailable().to_owned()),
            kind: Kind::Value(device_name(None).to_owned()),
        };
    }
    Row {
        id,
        title: title.to_owned(),
        sub: None,
        kind: Kind::Choice(device_name(chosen).to_owned()),
    }
}

fn volume_row(id: RowId, title: &str, sub: Option<&str>, percent: u16) -> Row {
    Row {
        id,
        title: title.to_owned(),
        sub: sub.map(str::to_owned),
        kind: Kind::Slider(Slider {
            value: volume_value(percent),
            min: 0.0,
            max: VOLUME_MAX,
            step: VOLUME_STEP,
            track: Track::Plain,
            says_sub: sub.is_some(),
        }),
    }
}

fn switch_row(id: RowId, title: &str, sub: Option<&str>, on: bool) -> Row {
    Row {
        id,
        title: title.to_owned(),
        sub: sub.map(str::to_owned),
        kind: Kind::Switch(on),
    }
}

#[cfg(test)]
mod tests {
    use super::{release_delay_ms, sensitivity_dbov, volume_percent, volume_value};

    #[test]
    fn the_sensitivity_and_the_delay_read_back_in_their_steps_and_ranges() {
        assert_eq!(sensitivity_dbov(-52.4), -52);
        assert_eq!(sensitivity_dbov(-90.0), -60);
        assert_eq!(sensitivity_dbov(3.0), 0);
        assert_eq!(release_delay_ms(203.0), 200);
        assert_eq!(release_delay_ms(5000.0), 1000);
        assert_eq!(release_delay_ms(-1.0), 0);
    }

    #[test]
    fn a_volume_reads_back_in_5_percent_steps_within_200() {
        assert_eq!(volume_percent(volume_value(72)), 70);
        assert_eq!(volume_percent(volume_value(100)), 100);
        assert_eq!(volume_percent(0.731), 75);
        assert_eq!(volume_percent(9.0), 200);
        assert_eq!(volume_percent(-1.0), 0);
    }
}
