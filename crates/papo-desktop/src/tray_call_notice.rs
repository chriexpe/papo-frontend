//! Whether this device was told that closing the window to the tray keeps a call going
//! (`docs/design.md` §17.8: "The first time on this device, a system notification says…"),
//! kept in this device's settings file so it is said once, ever.
//!
//! Owns the flag and its key; posting the notification is the shell's (`shell/call_quit.rs`).

use rune::prefs::Prefs;
use serde_json::Value;

use crate::device_settings::{Remembered, SettingsFile, Write};

/// `true` once the notification was posted.
const TOLD_KEY: &str = "call_tray_told";

/// The flag and where it is saved.
pub(crate) struct TrayCallNotice {
    told: bool,
    remembered: Remembered,
}

impl Default for TrayCallNotice {
    /// Not told, kept nowhere: before the settings file is read, and in tests.
    fn default() -> TrayCallNotice {
        TrayCallNotice::read(&Prefs::memory())
    }
}

impl TrayCallNotice {
    /// The flag in `prefs`, this device's settings file; one that can't be read is not told.
    pub(crate) fn read(prefs: &Prefs) -> TrayCallNotice {
        TrayCallNotice {
            told: prefs.get(TOLD_KEY).unwrap_or(false),
            remembered: Remembered::new(TOLD_KEY, SettingsFile::of(prefs)),
        }
    }

    /// Whether it was said on this device.
    pub(crate) fn told(&self) -> bool {
        self.told
    }

    /// It is being said now: kept for good; the write that keeps it, unless one is running.
    pub(crate) fn tell(&mut self) -> Option<Write> {
        self.told = true;
        self.remembered.remember(Value::Bool(true))
    }

    /// The write waiting behind the running one, if any.
    pub(crate) fn pending_write(&self) -> Option<Write> {
        self.remembered.pending()
    }

    /// The running write landed, or did not; the one to run next. A failed one keeps the flag
    /// for this run: it is said once per run at most.
    pub(crate) fn written(&mut self, ok: bool) -> Option<Write> {
        self.remembered.written(ok)
    }
}

#[cfg(test)]
mod tests {
    use rune::prefs::Prefs;

    use super::TrayCallNotice;

    #[test]
    fn told_once_is_told_for_good() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut notice = TrayCallNotice::read(&Prefs::at(&path));
        assert!(!notice.told());
        notice.tell().expect("a write").run().unwrap();
        assert_eq!(notice.written(true), None);
        assert!(TrayCallNotice::read(&Prefs::at(&path)).told());
    }
}
