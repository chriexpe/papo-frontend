//! Each person's volume for you in calls (`docs/design.md` §17.6: "per person, on this device,
//! remembered by their ID across calls"), in this device's settings file through
//! `rune::prefs`: read at launch, saved when a change is let go. Only people set apart from full
//! and unmuted are kept.
//!
//! Owns only where the volumes are kept; the call state holds them while the app runs
//! (`call`), and the call plays them through the SDK.

use std::collections::BTreeMap;

use papo_sdk::{PlaybackSettings, Uuid};
use rune::prefs::Prefs;
use serde_json::{Map, Value};

use crate::device_settings::{Remembered, SettingsFile, Write};

/// The volumes, as `{ "<user id>": { "gain_percent": 0..=200, "muted": bool } }`.
const VOLUMES_KEY: &str = "call_volumes";
const GAIN_KEY: &str = "gain_percent";
const MUTED_KEY: &str = "muted";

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
    pub(crate) fn read(prefs: &Prefs) -> (CallVolumes, BTreeMap<Uuid, PlaybackSettings>) {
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
    pub(crate) fn save(&mut self, volumes: &BTreeMap<Uuid, PlaybackSettings>) -> Option<Write> {
        let entries: Map<String, Value> = volumes
            .iter()
            .map(|(user, playback)| {
                let mut entry = Map::new();
                entry.insert(GAIN_KEY.to_owned(), Value::from(playback.gain_percent));
                entry.insert(MUTED_KEY.to_owned(), Value::from(playback.muted));
                (user.to_string(), Value::Object(entry))
            })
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

/// The entries of the saved object that read as a user and a volume.
fn read_entries(entries: &Map<String, Value>) -> BTreeMap<Uuid, PlaybackSettings> {
    entries
        .iter()
        .filter_map(|(user, entry)| {
            let user = Uuid::parse_str(user).ok()?;
            let gain = entry.get(GAIN_KEY)?.as_u64()?;
            let muted = entry.get(MUTED_KEY)?.as_bool()?;
            let gain = u16::try_from(gain).unwrap_or(u16::MAX);
            Some((user, PlaybackSettings::new(gain, muted)))
        })
        .filter(|(_, playback)| *playback != PlaybackSettings::default())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use papo_sdk::{PlaybackSettings, Uuid};
    use rune::prefs::Prefs;

    use super::{CallVolumes, VOLUMES_KEY};

    #[test]
    fn volumes_are_kept_by_person_and_read_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let (mut store, read) = CallVolumes::read(&Prefs::at(&path));
        assert_eq!(read, BTreeMap::new());
        let lia = Uuid::from_u128(2);
        let yuki = Uuid::from_u128(3);
        let volumes = BTreeMap::from([
            (lia, PlaybackSettings::new(150, false)),
            (yuki, PlaybackSettings::new(100, true)),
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
        });
        let write =
            crate::device_settings::SettingsFile::of(&prefs).write(vec![(VOLUMES_KEY, kept)]);
        write.run().unwrap();
        let (_, read) = CallVolumes::read(&Prefs::at(&path));
        assert_eq!(
            read,
            BTreeMap::from([(Uuid::from_u128(2), PlaybackSettings::new(200, false))])
        );
    }
}
