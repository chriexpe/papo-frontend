//! The shell's side of the Voice and video page (`docs/design.md` §17.9): each row's change,
//! Test microphone and Play a test sound.
//!
//! Test microphone opens the microphone only while it runs: pressed, never by itself when the
//! page opens (Christian, 2026-11-29); Stop the test ends it, and so do leaving the page, closing
//! the panel, hiding the window and quitting. While a call's microphone is open the meter shows
//! that call's level and the test opens nothing; otherwise the test opens the chosen microphone
//! itself and lets go of it before a call opens it (`papo-call`'s device tests). A microphone
//! chosen, the chosen one coming or going, or noise suppression changed starts the test again,
//! since it picks both when it opens. The level comes every 50 ms and redraws only when it
//! reads differently. Both tests show, and run, only once the devices are listed (`voice`).
//! The test stops whenever its row no longer shows: its page left, the panel closed, a search
//! typed over the page (the window's poll looks), the window hidden.
//!
//! Owns these transitions; the rows are `settings::rows::voice`'s, the settings `voice`'s.

use rune::Tx;

use super::{SettingChoice, Shell};
use crate::menu::{MenuAction, MenuItem};
use crate::settings::rows::{
    call_controls_name, input_mode_name, leaving_name, noise_level_name, release_delay_ms,
    sensitivity_dbov, volume_percent,
};
use crate::settings::{Change, PageId, RowId};
use crate::voice_settings::{CallControls, LeavingShows, VoiceSettings, noise_level_saved};
use papo_sdk::InputMode;

/// Test microphone, running.
pub(crate) struct MicTest {
    /// Which test it is: a level from an earlier one is dropped.
    number: u64,
    /// What the microphone sends, in dBov, while a level is heard.
    pub(super) level_dbov: Option<i8>,
    /// The test itself; none where no device tests exist (tests, no engine).
    running: Option<papo_call::MicrophoneTest>,
}

/// Play a test sound, playing.
pub(crate) struct Playing {
    number: u64,
    /// The sound, kept so it plays out; none where no device tests exist.
    _sound: Option<papo_call::TestSound>,
}

impl Shell {
    /// Test microphone: the meter shows what the microphone sends until it stops.
    pub(crate) fn start_microphone_test(&mut self) {
        if !self.device_tests_ready() {
            self.want_devices();
            return;
        }
        self.voice.tests_started += 1;
        let number = self.voice.tests_started;
        let settings = self.voice_settings();
        let test_settings = papo_call::MicrophoneTestSettings {
            input_volume_percent: settings.input_percent,
            processing: settings.processing(),
        };
        let running = match (&self.voice.media, &self.sdk) {
            (Some(media), Some(sdk)) => {
                let updates = sdk.updates();
                Some(media.tests.test_microphone(test_settings, move |level| {
                    updates.send(move |shell| shell.microphone_level(number, level));
                }))
            }
            _ => None,
        };
        self.voice.mic_test = Some(MicTest {
            number,
            level_dbov: None,
            running,
        });
    }

    /// Whether the device tests can run: the catalog listed the devices, so GStreamer runs (the
    /// tests' first steps need it, on the UI thread for the test sound).
    pub(super) fn device_tests_ready(&self) -> bool {
        self.voice.lists.is_some()
    }

    /// Stop the test, or the page it is on going away: the microphone closes.
    pub(crate) fn stop_microphone_test(&mut self) {
        // Dropping the test lets the microphone go, on the test's own thread.
        self.voice.mic_test = None;
    }

    /// The window's poll: Test microphone stops once its row no longer shows (the panel
    /// closed, another page, a search typed over it). Returns whether the view changed.
    pub(super) fn poll_microphone_test(&mut self) -> bool {
        if self.voice.mic_test.is_none() {
            return false;
        }
        let shown = self
            .settings
            .as_ref()
            .is_some_and(|panel| panel.page() == PageId::Voice && panel.query().is_empty());
        if shown {
            return false;
        }
        self.stop_microphone_test();
        true
    }

    /// A level from test `number`. Returns whether the meter reads differently.
    fn microphone_level(&mut self, number: u64, level_dbov: Option<i8>) -> bool {
        let Some(test) = self
            .voice
            .mic_test
            .as_mut()
            .filter(|test| test.number == number)
        else {
            return false;
        };
        if test.level_dbov == level_dbov {
            return false;
        }
        test.level_dbov = level_dbov;
        true
    }

    /// The input volume moved: a running test follows it at once.
    pub(super) fn mic_test_volume(&self) {
        let percent = self.voice_settings().input_percent;
        if let Some(running) = self
            .voice
            .mic_test
            .as_ref()
            .and_then(|test| test.running.as_ref())
        {
            running.set_input_volume(percent);
        }
    }

    /// The microphone or noise suppression changed: a running test starts again with them.
    pub(super) fn restart_microphone_test(&mut self) {
        if self.voice.mic_test.is_some() {
            self.stop_microphone_test();
            self.start_microphone_test();
        }
    }

    /// Play a test sound: once, at the output volume, on the chosen speaker or through the call
    /// that takes Papo's sound. A press while it plays does nothing.
    pub(super) fn play_test_sound(&mut self) {
        if self.voice.test_sound.is_some() {
            return;
        }
        if !self.device_tests_ready() {
            self.want_devices();
            return;
        }
        self.voice.tests_started += 1;
        let number = self.voice.tests_started;
        let output = self.voice_settings().output_percent;
        let sound = match (&self.voice.media, &self.sdk) {
            (Some(media), Some(sdk)) => {
                let updates = sdk.updates();
                let played = media.tests.play_test_sound(output, move || {
                    updates.send(move |shell| shell.test_sound_ended(number));
                });
                match played {
                    Ok(sound) => Some(sound),
                    Err(error) => {
                        log::warn!("the test sound can't play: {error:?}");
                        return;
                    }
                }
            }
            _ => None,
        };
        self.voice.test_sound = Some(Playing {
            number,
            _sound: sound,
        });
    }

    /// Test sound `number` ended by itself.
    fn test_sound_ended(&mut self, number: u64) -> bool {
        if self
            .voice
            .test_sound
            .as_ref()
            .is_some_and(|playing| playing.number == number)
        {
            self.voice.test_sound = None;
        }
        false
    }

    /// A Voice and video row's change: a volume's drag is heard at once and saved when it lets
    /// go; the rest are saved at once. Returns whether `change` was one of its rows'.
    pub(super) fn settings_voice_change(&mut self, change: &Change, tx: &mut Tx) -> bool {
        let current = self.voice_settings().clone();
        let Some(next) = applied(&current, change) else {
            return false;
        };
        let restart = next.noise_suppression != current.noise_suppression
            || next.noise_suppression_level != current.noise_suppression_level;
        // The card and the wakes follow where the controls show, not the saved value: folded,
        // they float either way.
        let place = self.call_controls_place();
        if next.input.input.mode != current.input.input.mode {
            // A key held for the other mode never pushes to talk in this one.
            self.call_keys_rebound();
            self.shortcuts_anywhere_lost();
            // The key row goes with its mode.
            self.push_to_talk_key_row_left();
        }
        if let Some(panel) = self.settings.as_mut() {
            panel.held(crate::settings::HeldEvent::Ended);
        }
        match change {
            Change::Slider { done: false, .. } => self.draw_voice(next),
            _ => self.set_voice(next, Some(change.row()), tx),
        }
        if restart {
            self.restart_microphone_test();
        }
        if self.call_controls_place() != place {
            // The card grew from the pill that no longer shows; who talks and the wakes follow
            // the pill that does.
            self.close_call_card();
            self.schedule_call_wake(tx);
        }
        true
    }
}

/// The menu of a voice setting chosen from a list: Noise suppression level, Input mode, Call
/// controls, When you leave a call. `None` for any other row.
pub(super) fn voice_choice_items(settings: &VoiceSettings, row: RowId) -> Option<Vec<MenuItem>> {
    Some(match row {
        RowId::NoiseSuppressionLevel => noise_level_items(settings.noise_suppression_level),
        RowId::InputMode => input_mode_items(settings.input.input.mode),
        RowId::CallControls => call_controls_items(settings.controls),
        RowId::LeavingCall => leaving_items(settings.leaving),
        _ => return None,
    })
}

/// Leaving the call's channel's menu: all three, `current` ticked.
pub(super) fn leaving_items(current: LeavingShows) -> Vec<MenuItem> {
    LeavingShows::ALL
        .into_iter()
        .map(|leaving| {
            MenuItem::plain(
                &format!("settings-leaving-call-{}", leaving.saved()),
                leaving_name(leaving),
                MenuAction::Setting(SettingChoice::LeavingCall(leaving)),
                false,
            )
            .with_radio(leaving == current)
        })
        .collect()
}

/// Noise suppression level's menu: all four levels, `current` ticked.
pub(super) fn noise_level_items(current: papo_sdk::NoiseSuppressionLevel) -> Vec<MenuItem> {
    papo_sdk::NoiseSuppressionLevel::ALL
        .into_iter()
        .map(|level| {
            MenuItem::plain(
                &format!("settings-noise-level-{}", noise_level_saved(level)),
                noise_level_name(level),
                MenuAction::Setting(SettingChoice::NoiseSuppressionLevel(level)),
                false,
            )
            .with_radio(level == current)
        })
        .collect()
}

/// Input mode's menu: both modes, `current` ticked.
pub(super) fn input_mode_items(current: InputMode) -> Vec<MenuItem> {
    [InputMode::VoiceActivity, InputMode::PushToTalk]
        .into_iter()
        .map(|mode| {
            MenuItem::plain(
                &format!("settings-input-mode-{mode:?}"),
                input_mode_name(mode),
                MenuAction::Setting(SettingChoice::InputMode(mode)),
                false,
            )
            .with_radio(mode == current)
        })
        .collect()
}

/// Call controls' menu: both places, `current` ticked.
pub(super) fn call_controls_items(current: CallControls) -> Vec<MenuItem> {
    CallControls::ALL
        .into_iter()
        .map(|controls| {
            MenuItem::plain(
                &format!("settings-call-controls-{}", controls.saved()),
                call_controls_name(controls),
                MenuAction::Setting(SettingChoice::CallControls(controls)),
                false,
            )
            .with_radio(controls == current)
        })
        .collect()
}

/// `current` with `change` applied, when `change` is a Voice and video row's.
fn applied(current: &VoiceSettings, change: &Change) -> Option<VoiceSettings> {
    let mut next = current.clone();
    match *change {
        Change::Switch(RowId::NoiseSuppression, on) => next.noise_suppression = on,
        Change::NoiseSuppressionLevel(level) => next.noise_suppression_level = level,
        Change::Switch(RowId::EchoCancellation, on) => next.echo_cancellation = on,
        Change::Switch(RowId::JoinMicOff, on) => next.join_mic_off = on,
        Change::Slider {
            row: RowId::InputVolume,
            value,
            ..
        } => next.input_percent = volume_percent(value),
        Change::Slider {
            row: RowId::OutputVolume,
            value,
            ..
        } => next.output_percent = volume_percent(value),
        Change::CallControls(controls) => next.controls = controls,
        Change::LeavingCall(leaving) => next.leaving = leaving,
        Change::InputMode(mode) => next.input.input.mode = mode,
        Change::Switch(RowId::AutoSensitivity, on) => next.input.input.automatic_sensitivity = on,
        Change::Slider {
            row: RowId::Sensitivity,
            value,
            ..
        } => next.input.input.sensitivity_dbov = sensitivity_dbov(value),
        Change::Slider {
            row: RowId::ReleaseDelay,
            value,
            ..
        } => next.input.input.release_delay_ms = release_delay_ms(value),
        _ => return None,
    }
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::applied;
    use crate::settings::{Change, RowId};
    use crate::voice_settings::{CallControls, VoiceSettings};

    #[test]
    fn each_row_sets_its_own_setting_and_others_set_nothing() {
        let current = VoiceSettings::default();
        let moved = Change::Slider {
            row: RowId::InputVolume,
            value: 0.72,
            done: false,
        };
        assert_eq!(applied(&current, &moved).unwrap().input_percent, 70);
        let placed = Change::CallControls(CallControls::AboveAccount);
        assert_eq!(
            applied(&current, &placed).unwrap().controls,
            CallControls::AboveAccount
        );
        assert!(
            applied(&current, &Change::Switch(RowId::JoinMicOff, true))
                .unwrap()
                .join_mic_off
        );
        assert_eq!(
            applied(&current, &Change::Switch(RowId::Grouped, true)),
            None
        );
    }
}
