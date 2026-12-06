//! The window's remembered layout (`docs/design.md` §3): whether a direct conversation shows
//! its profile pane, and whether the person folded the sidebar on a wide window (Ctrl+\). Both
//! start off; the last choice lives in this device's settings file through `rune::prefs`, read
//! at launch and saved on each change. The members pane's choice is kept for the window only
//! (`members_pane`).
//!
//! Owns only the settings; the panes are `shell::profile_pane`'s and `sidebar`'s.

use rune::prefs::Prefs;

use crate::device_settings::{Remembered, SettingsFile, Write};

/// "Show the profile pane in a direct conversation".
const DM_PROFILE_KEY: &str = "dm_profile_pane";
/// "The sidebar is folded by choice".
const SIDEBAR_FOLDED_KEY: &str = "sidebar_folded";

/// One remembered choice, which names its own writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutChoice {
    DmProfile,
    SidebarFolded,
}

/// The remembered layout, and where it is saved.
pub(crate) struct LayoutPrefs {
    dm_profile: bool,
    sidebar_folded: bool,
    dm_profile_saved: Remembered,
    sidebar_saved: Remembered,
}

impl Default for LayoutPrefs {
    /// Both off, kept nowhere: before the settings file is read, and in tests.
    fn default() -> LayoutPrefs {
        LayoutPrefs::read(&Prefs::memory())
    }
}

impl LayoutPrefs {
    /// The layout in `prefs`, this device's settings file; a missing or unreadable value is
    /// off.
    pub(crate) fn read(prefs: &Prefs) -> LayoutPrefs {
        let file = SettingsFile::of(prefs);
        LayoutPrefs {
            dm_profile: prefs.get(DM_PROFILE_KEY).unwrap_or(false),
            sidebar_folded: prefs.get(SIDEBAR_FOLDED_KEY).unwrap_or(false),
            dm_profile_saved: Remembered::new(DM_PROFILE_KEY, file.clone()),
            sidebar_saved: Remembered::new(SIDEBAR_FOLDED_KEY, file),
        }
    }

    pub(crate) fn dm_profile(&self) -> bool {
        self.dm_profile
    }

    /// Whether the person folded the sidebar on a wide window.
    pub(crate) fn sidebar_folded(&self) -> bool {
        self.sidebar_folded
    }

    /// Shows or hides the profile pane; the write that saves the choice, unless one is running
    /// (it then follows). A failed save keeps it for this run.
    pub(crate) fn set_dm_profile(&mut self, shown: bool) -> Option<Write> {
        self.dm_profile = shown;
        self.dm_profile_saved
            .remember(serde_json::Value::Bool(shown))
    }

    /// Folds or docks the sidebar by choice; saved as the profile pane's choice is.
    pub(crate) fn set_sidebar_folded(&mut self, folded: bool) -> Option<Write> {
        self.sidebar_folded = folded;
        self.sidebar_saved.remember(serde_json::Value::Bool(folded))
    }

    /// The writes waiting behind running ones, if any.
    pub(crate) fn pending_writes(&self) -> [Option<Write>; 2] {
        [
            self.dm_profile_saved.pending(),
            self.sidebar_saved.pending(),
        ]
    }

    /// `choice`'s running write landed, or did not; its write to run next.
    pub(crate) fn written(&mut self, choice: LayoutChoice, ok: bool) -> Option<Write> {
        match choice {
            LayoutChoice::DmProfile => self.dm_profile_saved.written(ok),
            LayoutChoice::SidebarFolded => self.sidebar_saved.written(ok),
        }
    }
}

#[cfg(test)]
mod tests {
    use rune::prefs::Prefs;

    use super::{DM_PROFILE_KEY, LayoutChoice, LayoutPrefs, SIDEBAR_FOLDED_KEY};

    #[test]
    fn the_profile_pane_is_hidden_until_shown_and_then_remembered() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut layout = LayoutPrefs::read(&Prefs::at(&path));
        assert!(!layout.dm_profile());
        layout.set_dm_profile(true).expect("a write").run().unwrap();
        assert_eq!(layout.written(LayoutChoice::DmProfile, true), None);
        assert_eq!(Prefs::at(&path).get::<bool>(DM_PROFILE_KEY), Some(true));
        let again = LayoutPrefs::read(&Prefs::at(&path));
        assert!(again.dm_profile(), "read back next launch");
    }

    #[test]
    fn folding_the_sidebar_is_remembered_beside_the_profile_pane() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut layout = LayoutPrefs::read(&Prefs::at(&path));
        assert!(!layout.sidebar_folded());
        let profile = layout.set_dm_profile(true).expect("a write");
        let sidebar = layout.set_sidebar_folded(true).expect("its own write");
        profile.run().unwrap();
        sidebar.run().unwrap();
        assert_eq!(layout.written(LayoutChoice::SidebarFolded, true), None);
        assert_eq!(layout.written(LayoutChoice::DmProfile, true), None);
        let again = LayoutPrefs::read(&Prefs::at(&path));
        assert!(again.sidebar_folded() && again.dm_profile());
        assert_eq!(Prefs::at(&path).get::<bool>(SIDEBAR_FOLDED_KEY), Some(true));
    }
}
