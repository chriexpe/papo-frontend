//! Voice and video's Input mode rows (`docs/design.md` §17.9): Input mode, then voice activity's
//! Automatic sensitivity and Sensitivity or push to talk's key and Release delay; and the
//! Shortcuts anywhere group, with the desktop's keys or, without its portal, the one line that
//! says what works instead. The page around them is `voice`'s.

use papo_sdk::{InputMode, MAX_RELEASE_DELAY_MS};

use super::voice::{AnywhereFacts, VoiceFacts, switch_row};
use super::{Group, Kind, Row, Slider, Track};
use crate::call_keys::Listening;
use crate::settings::RowId;
use crate::shortcuts_anywhere::Portal;
use crate::strings;

/// Sensitivity's floor on its slider, in dBov.
fn sensitivity_floor() -> f32 {
    f32::from(crate::input_settings::SENSITIVITY_FLOOR_DBOV)
}
/// Release delay's step on its slider, in milliseconds.
const RELEASE_DELAY_STEP_MS: u16 = 10;

/// Input mode, then voice activity's sensitivity or push to talk's key and delay.
pub(super) fn input_rows(voice: &VoiceFacts<'_>) -> Vec<Row> {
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
            // The desktop binds it: its key, set in its own dialog.
            _ if voice.anywhere.portal == Portal::Present => (
                anywhere_key(voice.anywhere.push_to_talk.as_deref()),
                strings::settings_shortcut_anywhere_sub(),
            ),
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
            Listening::Refused(refused) => (
                strings::settings_ptt_key_listening().to_owned(),
                match refused {
                    crate::push_to_talk_key::Refused::Types => strings::settings_ptt_key_types(),
                    crate::push_to_talk_key::Refused::Papos => strings::settings_ptt_key_papos(),
                    crate::push_to_talk_key::Refused::Unnamed => {
                        strings::settings_ptt_key_unnamed()
                    }
                },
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
                step: f32::from(RELEASE_DELAY_STEP_MS),
                track: Track::Plain,
                says_sub: true,
            }),
        });
        return rows;
    }
    let auto_sub = if voice.speech_detection_available == Some(false) {
        strings::settings_auto_sensitivity_unavailable()
    } else {
        strings::settings_auto_sensitivity_sub()
    };
    rows.push(switch_row(
        RowId::AutoSensitivity,
        strings::settings_auto_sensitivity(),
        Some(auto_sub),
        input.automatic_sensitivity,
    ));
    if !input.automatic_sensitivity {
        rows.push(Row {
            id: RowId::Sensitivity,
            title: strings::settings_sensitivity().to_owned(),
            sub: Some(strings::settings_sensitivity_sub().to_owned()),
            kind: Kind::Slider(Slider {
                value: f32::from(input.sensitivity_dbov),
                min: sensitivity_floor(),
                max: 0.0,
                step: 1.0,
                track: Track::Plain,
                says_sub: true,
            }),
        });
    }
    rows
}

/// Shortcuts anywhere (§17.9): the microphone's and the sound's shortcuts with the desktop's
/// keys, and where they are set; on a desktop without the portal, the one line that says what
/// works instead. Nothing until the portal was looked for.
pub(super) fn anywhere_group(anywhere: &AnywhereFacts) -> Option<Group> {
    let note = |line: &str| Row {
        id: RowId::ShortcutsNote,
        title: line.to_owned(),
        sub: None,
        kind: Kind::Note,
    };
    let rows = match anywhere.portal {
        Portal::Unknown => return None,
        Portal::Absent => vec![note(strings::settings_shortcuts_unavailable())],
        Portal::Present => vec![
            Row {
                id: RowId::ShortcutMicrophone,
                title: strings::settings_shortcut_mic().to_owned(),
                sub: Some(strings::settings_shortcut_anywhere_sub().to_owned()),
                kind: Kind::Key {
                    value: anywhere_key(anywhere.microphone.as_deref()),
                    listening: false,
                },
            },
            Row {
                id: RowId::ShortcutSound,
                title: strings::settings_shortcut_sound().to_owned(),
                sub: None,
                kind: Kind::Key {
                    value: anywhere_key(anywhere.sound.as_deref()),
                    listening: false,
                },
            },
            note(strings::settings_shortcuts_dialog()),
        ],
    };
    Some(Group {
        title: Some(strings::settings_shortcuts_anywhere().to_owned()),
        rows,
    })
}

/// A shortcut's key as the desktop describes it, or Not set.
fn anywhere_key(key: Option<&str>) -> String {
    key.unwrap_or(strings::settings_shortcut_unset()).to_owned()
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
    let level = value.clamp(sensitivity_floor(), 0.0).round();
    #[expect(clippy::cast_possible_truncation, reason = "clamped to -60..=0 above")]
    let level = level as i8;
    level
}

/// Release delay's slider value in milliseconds, on its 10 ms steps.
pub(crate) fn release_delay_ms(value: f32) -> u16 {
    let step = f32::from(RELEASE_DELAY_STEP_MS);
    let steps = (value.clamp(0.0, f32::from(MAX_RELEASE_DELAY_MS)) / step).round();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=100 steps above"
    )]
    let steps = steps as u16;
    steps * RELEASE_DELAY_STEP_MS
}

#[cfg(test)]
mod tests {
    use super::{release_delay_ms, sensitivity_dbov};

    #[test]
    fn the_sensitivity_and_the_delay_read_back_in_their_steps_and_ranges() {
        assert_eq!(sensitivity_dbov(-52.4), -52);
        assert_eq!(sensitivity_dbov(-90.0), -60);
        assert_eq!(sensitivity_dbov(3.0), 0);
        assert_eq!(release_delay_ms(203.0), 200);
        assert_eq!(release_delay_ms(5000.0), 1000);
        assert_eq!(release_delay_ms(-1.0), 0);
    }
}
