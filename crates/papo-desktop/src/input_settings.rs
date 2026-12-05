//! How Voice and video's Input mode and its rows are saved (`docs/design.md` §17.9): voice
//! activity with its sensitivity, or push to talk with its key and release delay. One of the
//! Voice and video settings (`voice_settings`), in the same file under their own keys; a missing
//! or unreadable value takes its default, a value out of range its nearest.

use papo_sdk::{InputMode, InputSettings};
use rune::prefs::Prefs;
use serde_json::{Value, json};

use crate::push_to_talk_key::PushToTalkKey;

/// The quietest sensitivity the page offers, in dBov: the Level meter's floor, so the mark sits
/// on it (the SDK takes down to `MIN_SENSITIVITY_DBOV`).
pub(crate) const SENSITIVITY_FLOOR_DBOV: i8 = -60;

/// "Input mode": `voice_activity` or `push_to_talk`.
const MODE_KEY: &str = "call_input_mode";
/// "Automatic sensitivity".
const AUTOMATIC_KEY: &str = "call_automatic_sensitivity";
/// "Sensitivity", in dBov.
const SENSITIVITY_KEY: &str = "call_sensitivity";
/// "Release delay", in milliseconds.
const RELEASE_DELAY_KEY: &str = "call_release_delay";
/// "Push to talk key", while Papo has the focus; absent while none is set.
const KEY_KEY: &str = "call_push_to_talk_key";
/// The person opened the desktop's dialog for Shortcuts anywhere once: Papo registers them at
/// launch from then on.
const SHORTCUTS_SET_KEY: &str = "call_shortcuts_set";

/// Input mode and what is set for each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct InputPrefs {
    /// The mode and its settings, as a call takes them.
    pub(crate) input: InputSettings,
    /// The key that pushes to talk while Papo has the focus; none by default (§17.10).
    pub(crate) key: Option<PushToTalkKey>,
    /// Shortcuts anywhere were set up once (`shell/shortcuts_anywhere.rs`).
    pub(crate) shortcuts_set: bool,
}

impl InputPrefs {
    /// What `prefs` holds.
    pub(crate) fn read(prefs: &Prefs) -> InputPrefs {
        let defaults = InputSettings::default();
        let mode = match prefs.get::<String>(MODE_KEY).as_deref() {
            Some("push_to_talk") => InputMode::PushToTalk,
            _ => InputMode::VoiceActivity,
        };
        let sensitivity =
            prefs
                .get::<i64>(SENSITIVITY_KEY)
                .map_or(defaults.sensitivity_dbov, |dbov| {
                    let floor = i64::from(SENSITIVITY_FLOOR_DBOV);
                    i8::try_from(dbov.clamp(floor, 0)).unwrap_or(SENSITIVITY_FLOOR_DBOV)
                });
        let release_delay = prefs
            .get::<i64>(RELEASE_DELAY_KEY)
            .map_or(defaults.release_delay_ms, |ms| {
                u16::try_from(ms.max(0)).unwrap_or(u16::MAX)
            });
        let input = InputSettings {
            mode,
            automatic_sensitivity: prefs
                .get(AUTOMATIC_KEY)
                .unwrap_or(defaults.automatic_sensitivity),
            sensitivity_dbov: sensitivity,
            release_delay_ms: release_delay,
        };
        InputPrefs {
            input: input.clamped(),
            key: prefs
                .get::<String>(KEY_KEY)
                .and_then(|saved| PushToTalkKey::of_saved(&saved)),
            shortcuts_set: prefs.get(SHORTCUTS_SET_KEY).unwrap_or(false),
        }
    }

    /// Every key, with its value.
    pub(crate) fn entries(&self) -> [(&'static str, Value); 6] {
        let mode = match self.input.mode {
            InputMode::PushToTalk => "push_to_talk",
            _ => "voice_activity",
        };
        [
            (MODE_KEY, json!(mode)),
            (AUTOMATIC_KEY, json!(self.input.automatic_sensitivity)),
            (SENSITIVITY_KEY, json!(self.input.sensitivity_dbov)),
            (RELEASE_DELAY_KEY, json!(self.input.release_delay_ms)),
            (
                KEY_KEY,
                self.key
                    .as_ref()
                    .and_then(PushToTalkKey::saved)
                    .map_or(Value::Null, |saved| json!(saved)),
            ),
            (SHORTCUTS_SET_KEY, json!(self.shortcuts_set)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Modifier;

    #[test]
    fn nothing_saved_is_voice_activity_with_automatic_sensitivity_and_no_key() {
        let read = InputPrefs::read(&Prefs::memory());
        assert_eq!(read, InputPrefs::default());
        assert_eq!(read.input.mode, InputMode::VoiceActivity);
        assert!(read.input.automatic_sensitivity);
        assert_eq!(read.key, None);
    }

    #[test]
    fn what_is_saved_reads_back_and_values_out_of_range_take_the_nearest() {
        let mut prefs = Prefs::memory();
        let saved = InputPrefs {
            input: InputSettings {
                mode: InputMode::PushToTalk,
                automatic_sensitivity: false,
                sensitivity_dbov: -40,
                release_delay_ms: 350,
            },
            key: Some(PushToTalkKey::Modifier(Modifier::ControlRight)),
            shortcuts_set: true,
        };
        for (key, value) in saved.entries() {
            prefs.set(key, &value).unwrap();
        }
        assert_eq!(InputPrefs::read(&prefs), saved);

        prefs.set(SENSITIVITY_KEY, &-500).unwrap();
        prefs.set(RELEASE_DELAY_KEY, &90_000).unwrap();
        prefs.set(KEY_KEY, &"a").unwrap();
        let wild = InputPrefs::read(&prefs);
        assert_eq!(wild.input.sensitivity_dbov, SENSITIVITY_FLOOR_DBOV);
        assert_eq!(wild.input.release_delay_ms, papo_sdk::MAX_RELEASE_DELAY_MS);
        prefs.set(RELEASE_DELAY_KEY, &-5).unwrap();
        assert_eq!(InputPrefs::read(&prefs).input.release_delay_ms, 0);
        assert_eq!(wild.key, None, "a key that types is never taken");
    }
}
