//! Which of the members pane's groups each server keeps folded (`docs/design.md` §10, Members
//! pane: "every header folds and unfolds, remembered per server"), on this device, in its
//! settings file through `rune::prefs`: read at launch, saved on each fold or unfold.
//!
//! Only a choice someone made is kept; without one a group takes its default: Online open,
//! Offline folded on a server of more than 100 members.
//!
//! Owns the choices and where they are kept; the headers and the listing are the pane's.

use std::collections::BTreeMap;

use rune::prefs::Prefs;
use serde_json::{Map, Value};

use crate::device_settings::{Remembered, SettingsFile, Write};

/// The choices, as `{ "<server id>": { "online": <folded>, "offline": <folded> } }`.
const FOLDS_KEY: &str = "member_group_folds";

/// Above this many members Offline starts folded.
pub(crate) const OFFLINE_FOLDED_ABOVE: usize = 100;

/// One of the pane's groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MemberGroup {
    /// Available, Away and Busy.
    Online,
    /// Everyone else.
    Offline,
}

impl MemberGroup {
    fn saved_as(self) -> &'static str {
        match self {
            MemberGroup::Online => "online",
            MemberGroup::Offline => "offline",
        }
    }

    /// Folded unless someone chose: Offline on a server of more than
    /// [`OFFLINE_FOLDED_ABOVE`] members (all of them, so it never flips as people come and go).
    fn folded_by_default(self, members: usize) -> bool {
        self == MemberGroup::Offline && members > OFFLINE_FOLDED_ABOVE
    }
}

/// Each server's folded groups, and where they are saved.
pub(crate) struct MemberFolds {
    /// By server (its `ServerId` as text), by group: folded.
    chosen: BTreeMap<String, BTreeMap<&'static str, bool>>,
    remembered: Remembered,
}

impl Default for MemberFolds {
    /// None chosen, kept nowhere: before the settings file is read, and in tests.
    fn default() -> MemberFolds {
        MemberFolds::read(&Prefs::memory())
    }
}

impl MemberFolds {
    /// The choices in `prefs`, this device's settings file; an entry that can't be read is
    /// left out (the default).
    pub(crate) fn read(prefs: &Prefs) -> MemberFolds {
        let chosen = prefs
            .get::<Value>(FOLDS_KEY)
            .and_then(|value| value.as_object().map(read_servers))
            .unwrap_or_default();
        MemberFolds {
            chosen,
            remembered: Remembered::new(FOLDS_KEY, SettingsFile::of(prefs)),
        }
    }

    /// Whether `server`, of `members` people in all, shows `group` folded.
    pub(crate) fn folded(&self, server: &str, group: MemberGroup, members: usize) -> bool {
        self.chosen
            .get(server)
            .and_then(|groups| groups.get(group.saved_as()))
            .copied()
            .unwrap_or_else(|| group.folded_by_default(members))
    }

    /// `server` shows `group` folded or not, by choice; the write that saves it, unless one is
    /// running (it then follows). A failed save keeps it for this run.
    pub(crate) fn choose(
        &mut self,
        server: &str,
        group: MemberGroup,
        folded: bool,
    ) -> Option<Write> {
        self.chosen
            .entry(server.to_owned())
            .or_default()
            .insert(group.saved_as(), folded);
        let servers: Map<String, Value> = self
            .chosen
            .iter()
            .map(|(server, groups)| {
                let groups: Map<String, Value> = groups
                    .iter()
                    .map(|(group, folded)| ((*group).to_owned(), Value::Bool(*folded)))
                    .collect();
                (server.clone(), Value::Object(groups))
            })
            .collect();
        self.remembered.remember(Value::Object(servers))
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

/// The saved servers whose groups read as known groups and booleans.
fn read_servers(servers: &Map<String, Value>) -> BTreeMap<String, BTreeMap<&'static str, bool>> {
    servers
        .iter()
        .filter_map(|(server, groups)| {
            let groups: BTreeMap<&'static str, bool> = [MemberGroup::Online, MemberGroup::Offline]
                .into_iter()
                .filter_map(|group| {
                    let folded = groups.get(group.saved_as())?.as_bool()?;
                    Some((group.saved_as(), folded))
                })
                .collect();
            (!groups.is_empty()).then(|| (server.clone(), groups))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use rune::prefs::Prefs;

    use super::{MemberFolds, MemberGroup};

    #[test]
    fn offline_starts_folded_above_a_hundred_members_and_online_open() {
        let folds = MemberFolds::default();
        assert!(!folds.folded("lumen", MemberGroup::Online, 5_000));
        assert!(!folds.folded("lumen", MemberGroup::Offline, 100));
        assert!(folds.folded("lumen", MemberGroup::Offline, 101));
    }

    #[test]
    fn a_choice_is_kept_per_server_and_read_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut folds = MemberFolds::read(&Prefs::at(&path));
        folds
            .choose("lumen", MemberGroup::Offline, false)
            .expect("a write")
            .run()
            .unwrap();
        assert_eq!(folds.written(true), None);
        let again = MemberFolds::read(&Prefs::at(&path));
        assert!(
            !again.folded("lumen", MemberGroup::Offline, 5_000),
            "unfolded by choice"
        );
        assert!(
            again.folded("asilo", MemberGroup::Offline, 5_000),
            "another server's default"
        );
    }
}
