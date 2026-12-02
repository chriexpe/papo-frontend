//! Each person's volumes for you in calls (`docs/design.md` §17.6: "per person, on this device,
//! remembered by their ID across calls"), their voice's and their share's sound's, in this
//! device's settings file through `rune::prefs`: read at launch, saved when a change is let go.
//! Only volumes set apart from full and unmuted are kept.
//!
//! Owns only where the volumes are kept; the call state holds them while the app runs
//! (`call`), and the call plays them through the SDK.

use std::collections::BTreeMap;

use papo_sdk::{AudioSource, AudioTarget, PlaybackSettings, Uuid};
use rune::prefs::Prefs;
use serde_json::{Map, Value};

use crate::device_settings::{Remembered, SettingsFile, Write};

/// The volumes, as `{ "<user id>": { "gain_percent": 0..=200, "muted": bool, "screen": {
/// "gain_percent", "muted" } } }`: the voice's at the top of each person's entry, their share's
/// sound's under `screen`, each only when set apart.
const VOLUMES_KEY: &str = "call_volumes";
const GAIN_KEY: &str = "gain_percent";
const MUTED_KEY: &str = "muted";
const SCREEN_KEY: &str = "screen";

/// Where the volumes are saved.
pub(crate) struct CallVolumes {
    remembered: Remembered,
}

impl Default for CallVolumes {
    /// Kept nowhere: before the settings file is read, and in tests.
    fn default() -> CallVolumes {
        CallVolumes::read(&Prefs::memory()).0
    }
}

impl CallVolumes {
    /// The volumes in `prefs`, this device's settings file; an entry that can't be read is
    /// left out (full and unmuted).
    pub(crate) fn read(prefs: &Prefs) -> (CallVolumes, BTreeMap<AudioTarget, PlaybackSettings>) {
        let volumes = prefs
            .get::<Value>(VOLUMES_KEY)
            .and_then(|value| value.as_object().map(read_entries))
            .unwrap_or_default();
        let store = CallVolumes {
            remembered: Remembered::new(VOLUMES_KEY, SettingsFile::of(prefs)),
        };
        (store, volumes)
    }

    /// Saves `volumes`; the write that saves them, unless one is running (it then follows). A
    /// failed save keeps them for this run.
    pub(crate) fn save(
        &mut self,
        volumes: &BTreeMap<AudioTarget, PlaybackSettings>,
    ) -> Option<Write> {
        let mut entries: BTreeMap<Uuid, Map<String, Value>> = BTreeMap::new();
        for (target, playback) in volumes {
            let entry = entries.entry(target.user).or_default();
            match target.source {
                AudioSource::Microphone => write_volume(entry, *playback),
                AudioSource::Screen => {
                    let mut screen = Map::new();
                    write_volume(&mut screen, *playback);
                    entry.insert(SCREEN_KEY.to_owned(), Value::Object(screen));
                }
            }
        }
        let entries: Map<String, Value> = entries
            .into_iter()
            .map(|(user, entry)| (user.to_string(), Value::Object(entry)))
            .collect();
        self.remembered.remember(Value::Object(entries))
    }

    /// The write waiting behind the running one, if any.
    pub(crate) fn pending_write(&self) -> Option<Write> {
        self.remembered.pending()
    }

    /// The running write landed, or did not; the one to run next.
    pub(crate) fn written(&mut self, ok: bool) -> Option<Write> {
        self.remembered.written(ok)
    }
}

fn write_volume(entry: &mut Map<String, Value>, playback: PlaybackSettings) {
    entry.insert(GAIN_KEY.to_owned(), Value::from(playback.gain_percent));
    entry.insert(MUTED_KEY.to_owned(), Value::from(playback.muted));
}

/// The entries of the saved object that read as a user and a volume, of their voice, of their
/// share's sound, or both.
fn read_entries(entries: &Map<String, Value>) -> BTreeMap<AudioTarget, PlaybackSettings> {
    let mut volumes = BTreeMap::new();
    for (user, entry) in entries {
        let Ok(user) = Uuid::parse_str(user) else {
            continue;
        };
        let voice = read_volume(entry).map(|playback| (AudioTarget::microphone(user), playback));
        let screen = entry
            .get(SCREEN_KEY)
            .and_then(read_volume)
            .map(|playback| (AudioTarget::screen(user), playback));
        volumes.extend(voice.into_iter().chain(screen));
    }
    volumes.retain(|_, playback| *playback != PlaybackSettings::default());
    volumes
}

/// One volume: its gain (past 200 % is 200 %) and whether it is muted.
fn read_volume(entry: &Value) -> Option<PlaybackSettings> {
    let gain = entry.get(GAIN_KEY)?.as_u64()?;
    let muted = entry.get(MUTED_KEY)?.as_bool()?;
    let gain = u16::try_from(gain).unwrap_or(u16::MAX);
    Some(PlaybackSettings::new(gain, muted))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use papo_sdk::{AudioTarget, PlaybackSettings, Uuid};
    use rune::prefs::Prefs;

    use super::{CallVolumes, VOLUMES_KEY};

    #[test]
    fn voice_and_share_volumes_are_kept_by_person_and_read_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let (mut store, read) = CallVolumes::read(&Prefs::at(&path));
        assert_eq!(read, BTreeMap::new());
        let lia = Uuid::from_u128(2);
        let yuki = Uuid::from_u128(3);
        let volumes = BTreeMap::from([
            (
                AudioTarget::microphone(lia),
                PlaybackSettings::new(150, false),
            ),
            (AudioTarget::screen(lia), PlaybackSettings::new(100, true)),
            (
                AudioTarget::microphone(yuki),
                PlaybackSettings::new(100, true),
            ),
            // A share turned down, their voice left full.
            (
                AudioTarget::screen(Uuid::from_u128(4)),
                PlaybackSettings::new(60, false),
            ),
        ]);
        store.save(&volumes).expect("a write").run().unwrap();
        assert_eq!(store.written(true), None);
        assert_eq!(CallVolumes::read(&Prefs::at(&path)).1, volumes);
    }

    #[test]
    fn an_entry_that_cannot_be_read_is_left_out_and_a_gain_past_200_is_200() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let prefs = Prefs::at(&path);
        let kept = serde_json::json!({
            "not-a-user": { "gain_percent": 50, "muted": false },
            Uuid::from_u128(2).to_string(): { "gain_percent": 900, "muted": false },
            Uuid::from_u128(3).to_string(): { "gain_percent": "loud" },
            // A share's volume that can't be read leaves the voice's.
            Uuid::from_u128(4).to_string(): { "gain_percent": 50, "muted": false,
                "screen": { "gain_percent": 20 } },
        });
        let write =
            crate::device_settings::SettingsFile::of(&prefs).write(vec![(VOLUMES_KEY, kept)]);
        write.run().unwrap();
        let (_, read) = CallVolumes::read(&Prefs::at(&path));
        assert_eq!(
            read,
            BTreeMap::from([
                (
                    AudioTarget::microphone(Uuid::from_u128(2)),
                    PlaybackSettings::new(200, false)
                ),
                (
                    AudioTarget::microphone(Uuid::from_u128(4)),
                    PlaybackSettings::new(50, false)
                ),
            ])
        );
    }
}
