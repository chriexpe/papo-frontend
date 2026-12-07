//! The Voice and video settings (`docs/design.md` §17.9): the microphone, speaker and camera
//! calls use, the input and output volume, Input mode (`input_settings`), noise suppression and
//! echo cancellation,
//! where the call controls sit (§17.3) and whether a Join starts with the microphone off. All are
//! this device's.
//!
//! Owns the values, their defaults and their keys in this device's settings file. A chosen device
//! is kept with the name it had when chosen, so a notice can still name it once it is gone. A
//! change shows at once and is written off the UI thread; a failed write takes the settings back
//! to what the file holds. Opening the devices is `call_devices`'; what a call does with the rest
//! is `call`'s.

use rune::prefs::Prefs;
use serde_json::{Value, json};

use crate::device_settings::{SettingsFile, Stored, Write};
use crate::input_settings::InputPrefs;
use papo_sdk::{AudioProcessing, LocalVolumes, MAX_LOCAL_VOLUME_PERCENT, NoiseSuppressionLevel};

/// "Microphone": `{ "id": …, "name": … }`, or absent for the system default.
const MICROPHONE_KEY: &str = "call_microphone";
/// "Speaker", as Microphone.
const SPEAKER_KEY: &str = "call_speaker";
/// "Camera", as Microphone.
const CAMERA_KEY: &str = "call_camera";
/// "Input volume", 0–200 %.
const INPUT_VOLUME_KEY: &str = "call_input_volume";
/// "Output volume", 0–200 %.
const OUTPUT_VOLUME_KEY: &str = "call_output_volume";
/// "Echo cancellation".
const ECHO_KEY: &str = "call_echo_cancellation";
/// "Noise suppression".
const NOISE_KEY: &str = "call_noise_suppression";
/// "Noise suppression level": `low`, `moderate`, `high` or `very_high`.
const NOISE_LEVEL_KEY: &str = "call_noise_suppression_level";

pub(crate) fn noise_level_saved(level: NoiseSuppressionLevel) -> &'static str {
    match level {
        NoiseSuppressionLevel::Low => "low",
        NoiseSuppressionLevel::Moderate => "moderate",
        NoiseSuppressionLevel::High => "high",
        NoiseSuppressionLevel::VeryHigh => "very_high",
    }
}

fn noise_level_of_saved(saved: &str) -> Option<NoiseSuppressionLevel> {
    NoiseSuppressionLevel::ALL
        .into_iter()
        .find(|&level| noise_level_saved(level) == saved)
}
/// "Join with the microphone off".
const JOIN_MIC_OFF_KEY: &str = "call_join_mic_off";
/// "Call controls": `floating` or `above_account`.
const CONTROLS_KEY: &str = "call_controls";

/// "Leaving the call's channel": `pill`, `picture_in_picture` or `here`.
const LEAVING_KEY: &str = "call_leaving_shows";

/// What shows in another conversation when you leave a call's channel while someone's video is
/// on (§17.4; Christian, 2026-12-02: a choice, with the floating pill only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum LeavingShows {
    /// Only the pill.
    Pill,
    /// The floating video under the pill.
    #[default]
    PictureInPicture,
    /// The call's stage, brought into the conversation.
    Here,
}

impl LeavingShows {
    /// All three, in the menu's order.
    pub(crate) const ALL: [LeavingShows; 3] = [
        LeavingShows::Pill,
        LeavingShows::PictureInPicture,
        LeavingShows::Here,
    ];

    /// How it is saved.
    pub(crate) fn saved(self) -> &'static str {
        match self {
            LeavingShows::Pill => "pill",
            LeavingShows::PictureInPicture => "picture_in_picture",
            LeavingShows::Here => "here",
        }
    }

    fn of_saved(saved: &str) -> Option<LeavingShows> {
        LeavingShows::ALL
            .into_iter()
            .find(|shows| shows.saved() == saved)
    }
}

/// A device chosen for calls: its stable id, and its name when it was chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChosenDevice {
    pub(crate) id: String,
    pub(crate) name: String,
}

/// Where the call pill sits while you are in a call (§17.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum CallControls {
    /// In the header, one gap after the title pill.
    #[default]
    Floating,
    /// One gap above the account pill, as wide.
    AboveAccount,
}

impl CallControls {
    /// Both, in the menu's order.
    pub(crate) const ALL: [CallControls; 2] = [CallControls::Floating, CallControls::AboveAccount];

    /// How it is saved.
    pub(crate) fn saved(self) -> &'static str {
        match self {
            CallControls::Floating => "floating",
            CallControls::AboveAccount => "above_account",
        }
    }

    fn of_saved(saved: &str) -> Option<CallControls> {
        CallControls::ALL
            .into_iter()
            .find(|controls| controls.saved() == saved)
    }
}

/// Everything slice A's Voice and video page holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VoiceSettings {
    /// None for the system default.
    pub(crate) microphone: Option<ChosenDevice>,
    /// None for the system default.
    pub(crate) speaker: Option<ChosenDevice>,
    /// The camera chosen for calls and Test camera; none for the system's default.
    pub(crate) camera: Option<ChosenDevice>,
    /// The microphone's gain before anything is sent, 0–200 %.
    pub(crate) input_percent: u16,
    /// The call's sound as a whole, 0–200 %.
    pub(crate) output_percent: u16,
    pub(crate) echo_cancellation: bool,
    pub(crate) noise_suppression: bool,
    pub(crate) noise_suppression_level: NoiseSuppressionLevel,
    /// A Join starts with the microphone off.
    pub(crate) join_mic_off: bool,
    pub(crate) controls: CallControls,
    /// What shows when you leave the call's channel with video on (the floating pill only).
    pub(crate) leaving: LeavingShows,
    /// Input mode, its settings and the push-to-talk key.
    pub(crate) input: InputPrefs,
}

impl Default for VoiceSettings {
    /// The system's devices at full volume, both processings on (A2b), the microphone on at
    /// Join, the pill floating.
    fn default() -> VoiceSettings {
        let processing = AudioProcessing::default();
        VoiceSettings {
            microphone: None,
            speaker: None,
            camera: None,
            input_percent: 100,
            output_percent: 100,
            echo_cancellation: processing.echo_cancellation,
            noise_suppression: processing.noise_suppression,
            noise_suppression_level: processing.noise_suppression_level,
            join_mic_off: false,
            controls: CallControls::Floating,
            leaving: LeavingShows::PictureInPicture,
            input: InputPrefs::default(),
        }
    }
}

impl VoiceSettings {
    /// The input and output volume, as a call takes them.
    pub(crate) fn volumes(&self) -> LocalVolumes {
        LocalVolumes::new(self.input_percent, self.output_percent)
    }

    /// Echo cancellation and noise suppression, as a call takes them.
    pub(crate) fn processing(&self) -> AudioProcessing {
        AudioProcessing {
            echo_cancellation: self.echo_cancellation,
            noise_suppression: self.noise_suppression,
            noise_suppression_level: self.noise_suppression_level,
        }
    }
}

/// The Voice and video settings and where they are saved.
pub(crate) struct VoiceStore {
    stored: Stored<VoiceSettings>,
    file: SettingsFile,
}

impl Default for VoiceStore {
    /// The defaults, kept nowhere: before the settings file is read, and in tests.
    fn default() -> VoiceStore {
        VoiceStore::read(&Prefs::memory())
    }
}

impl VoiceStore {
    /// The settings in `prefs`, this device's settings file; a missing or unreadable value
    /// takes its default, a volume past 200 % is 200 %.
    pub(crate) fn read(prefs: &Prefs) -> VoiceStore {
        let defaults = VoiceSettings::default();
        let percent = |key: &str, default: u16| {
            prefs
                .get::<u64>(key)
                .map_or(default, |value| u16::try_from(value).unwrap_or(u16::MAX))
                .min(MAX_LOCAL_VOLUME_PERCENT)
        };
        let settings = VoiceSettings {
            microphone: prefs
                .get::<Value>(MICROPHONE_KEY)
                .and_then(|value| device(&value)),
            speaker: prefs
                .get::<Value>(SPEAKER_KEY)
                .and_then(|value| device(&value)),
            camera: prefs
                .get::<Value>(CAMERA_KEY)
                .and_then(|value| device(&value)),
            input_percent: percent(INPUT_VOLUME_KEY, defaults.input_percent),
            output_percent: percent(OUTPUT_VOLUME_KEY, defaults.output_percent),
            echo_cancellation: prefs.get(ECHO_KEY).unwrap_or(defaults.echo_cancellation),
            noise_suppression: prefs.get(NOISE_KEY).unwrap_or(defaults.noise_suppression),
            noise_suppression_level: prefs
                .get::<String>(NOISE_LEVEL_KEY)
                .and_then(|saved| noise_level_of_saved(&saved))
                .unwrap_or(defaults.noise_suppression_level),
            join_mic_off: prefs.get(JOIN_MIC_OFF_KEY).unwrap_or(defaults.join_mic_off),
            controls: prefs
                .get::<String>(CONTROLS_KEY)
                .and_then(|saved| CallControls::of_saved(&saved))
                .unwrap_or(defaults.controls),
            leaving: prefs
                .get::<String>(LEAVING_KEY)
                .and_then(|saved| LeavingShows::of_saved(&saved))
                .unwrap_or(defaults.leaving),
            input: InputPrefs::read(prefs),
        };
        VoiceStore {
            stored: Stored::new(settings),
            file: SettingsFile::of(prefs),
        }
    }

    /// The settings that apply now.
    pub(crate) fn settings(&self) -> &VoiceSettings {
        self.stored.shown()
    }

    /// Shows `settings` at once; the settings to write now, unless a write is running (they then
    /// follow it) or nothing changed.
    pub(crate) fn change(&mut self, settings: VoiceSettings) -> Option<VoiceSettings> {
        self.stored.change(settings)
    }

    /// The write of `settings` landed (`ok`) or did not, which takes them back to what the file
    /// holds; the settings to write next.
    pub(crate) fn written(&mut self, settings: VoiceSettings, ok: bool) -> Option<VoiceSettings> {
        self.stored.written(settings, ok)
    }

    /// The write of the change waiting behind the running one, if any.
    pub(crate) fn pending_write(&self) -> Option<Write> {
        self.stored
            .pending()
            .map(|settings| self.file.write(entries(settings)))
    }

    /// The write that saves `settings`: the keys that differ from what the file holds.
    pub(crate) fn write_of(&self, settings: &VoiceSettings) -> Write {
        let saved = entries(self.stored.saved());
        let entries = entries(settings)
            .into_iter()
            .filter(|entry| !saved.contains(entry))
            .collect();
        self.file.write(entries)
    }
}

/// A saved device, if it reads as one.
fn device(value: &Value) -> Option<ChosenDevice> {
    let id = value.get("id")?.as_str()?;
    let name = value.get("name")?.as_str()?;
    (!id.is_empty()).then(|| ChosenDevice {
        id: id.to_owned(),
        name: name.to_owned(),
    })
}

/// Every key of `settings`, with its value.
fn entries(settings: &VoiceSettings) -> Vec<(&'static str, Value)> {
    let device = |chosen: &Option<ChosenDevice>| {
        chosen.as_ref().map_or(
            Value::Null,
            |chosen| json!({ "id": chosen.id, "name": chosen.name }),
        )
    };
    let mut entries = vec![
        (MICROPHONE_KEY, device(&settings.microphone)),
        (SPEAKER_KEY, device(&settings.speaker)),
        (CAMERA_KEY, device(&settings.camera)),
        (INPUT_VOLUME_KEY, json!(settings.input_percent)),
        (OUTPUT_VOLUME_KEY, json!(settings.output_percent)),
        (ECHO_KEY, json!(settings.echo_cancellation)),
        (NOISE_KEY, json!(settings.noise_suppression)),
        (
            NOISE_LEVEL_KEY,
            json!(noise_level_saved(settings.noise_suppression_level)),
        ),
        (JOIN_MIC_OFF_KEY, json!(settings.join_mic_off)),
        (CONTROLS_KEY, json!(settings.controls.saved())),
        (LEAVING_KEY, json!(settings.leaving.saved())),
    ];
    entries.extend(settings.input.entries());
    entries
}

#[cfg(test)]
mod tests {
    use rune::prefs::Prefs;
    use serde_json::json;

    use super::{
        CallControls, ChosenDevice, INPUT_VOLUME_KEY, LeavingShows, MICROPHONE_KEY, NOISE_KEY,
        NOISE_LEVEL_KEY, VoiceSettings, VoiceStore,
    };

    #[test]
    fn nothing_saved_is_the_system_s_devices_at_full_volume_with_both_processings() {
        let store = VoiceStore::read(&Prefs::memory());
        assert_eq!(*store.settings(), VoiceSettings::default());
        assert_eq!(store.settings().controls, CallControls::Floating);
        assert!(store.settings().echo_cancellation && store.settings().noise_suppression);
        assert!(!store.settings().join_mic_off);
    }

    #[test]
    fn settings_saved_before_the_level_read_it_as_low() {
        let mut prefs = Prefs::memory();
        prefs.set(NOISE_KEY, &true).unwrap();
        let store = VoiceStore::read(&prefs);
        assert!(store.settings().noise_suppression);
        assert_eq!(
            store.settings().noise_suppression_level,
            papo_sdk::NoiseSuppressionLevel::Low
        );
        // A value this version doesn't know reads as the default too.
        prefs.set(NOISE_LEVEL_KEY, &"deafening").unwrap();
        assert_eq!(
            VoiceStore::read(&prefs).settings().noise_suppression_level,
            papo_sdk::NoiseSuppressionLevel::Low
        );
    }

    #[test]
    fn a_change_is_written_and_read_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut store = VoiceStore::read(&Prefs::at(&path));
        let changed = VoiceSettings {
            microphone: Some(ChosenDevice {
                id: "alsa_input.usb-Yeti".to_owned(),
                name: "Yeti Stereo Microphone".to_owned(),
            }),
            speaker: None,
            camera: None,
            input_percent: 72,
            output_percent: 150,
            echo_cancellation: false,
            noise_suppression: true,
            noise_suppression_level: papo_sdk::NoiseSuppressionLevel::High,
            join_mic_off: true,
            controls: CallControls::AboveAccount,
            leaving: LeavingShows::Here,
            input: crate::input_settings::InputPrefs::default(),
        };
        let written = store.change(changed.clone()).expect("a write");
        store.write_of(&written).run().unwrap();
        assert_eq!(store.written(written, true), None);
        assert_eq!(*VoiceStore::read(&Prefs::at(&path)).settings(), changed);
    }

    #[test]
    fn a_device_that_cannot_be_read_is_the_default_and_a_volume_past_200_is_200() {
        let mut prefs = Prefs::memory();
        prefs
            .set(MICROPHONE_KEY, &json!({ "id": "", "name": "x" }))
            .unwrap();
        prefs.set(INPUT_VOLUME_KEY, &900).unwrap();
        let store = VoiceStore::read(&prefs);
        assert_eq!(store.settings().microphone, None);
        assert_eq!(store.settings().input_percent, 200);
    }
}
