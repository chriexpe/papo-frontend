//! The first run (`docs/design.md` §7: "Appearance, then the server, then the account"): which
//! step shows, and whether this device has finished it, kept in its settings file.
//!
//! A first run is a profile with no saved account that never had one: once any account is saved,
//! the device has finished it for good, so signing the last account out, removing the last
//! server or a session that expired never brings the Appearance step back. Before that a relaunch
//! starts at Appearance again, every choice kept (they are device settings, saved as made).
//!
//! Owns the step and the flag; the steps' views are `first_run::view` and the sign-in screens',
//! and what each step does is the shell's (`shell/first_run.rs`).

pub(crate) mod showroom_shell;
pub(crate) mod view;

use papo_sdk::Uuid;
use rune::prefs::Prefs;
use serde_json::Value;

use crate::device_settings::{Remembered, SettingsFile, Write};

/// `true` once an account was saved on this device.
const DONE_KEY: &str = "first_run_done";

/// Where the first run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Not a first run.
    Off,
    /// The Appearance step: the settings column and the showroom, on `channel`.
    Appearance { channel: Uuid },
    /// The server and account screens, with "← Appearance" back to the showroom on `channel`.
    Server { channel: Uuid },
}

/// How much of the showroom the window has room for beside the Appearance step's column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Room {
    /// None: the column takes the window (the showroom is an example, the choices are the step).
    None,
    /// Its conversation alone.
    Conversation,
    /// The channel pane and the conversation.
    Full,
}

impl Room {
    /// The narrowest window that keeps the showroom beside the column, in points.
    const SHOWROOM_MIN_WINDOW_PT: f32 = 760.0;
    /// The narrowest window that shows the showroom's channel pane too, in points.
    const FULL_MIN_WINDOW_PT: f32 = 1040.0;

    /// The room in a window `width_pt` wide.
    pub(crate) fn of(width_pt: f32) -> Room {
        if width_pt >= Room::FULL_MIN_WINDOW_PT {
            Room::Full
        } else if width_pt >= Room::SHOWROOM_MIN_WINDOW_PT {
            Room::Conversation
        } else {
            Room::None
        }
    }
}

/// Whether this device finished the first run, and where that is saved.
pub(crate) struct FirstRun {
    done: bool,
    /// Whether the settings file holds the flag (read there, or written this run).
    kept: bool,
    /// Whether a write of the flag is running.
    writing: bool,
    remembered: Remembered,
}

impl Default for FirstRun {
    /// Not finished, kept nowhere: before the settings file is read, and in tests.
    fn default() -> FirstRun {
        FirstRun::read(&Prefs::memory())
    }
}

impl FirstRun {
    /// The flag in `prefs`, this device's settings file; one that can't be read is not finished.
    pub(crate) fn read(prefs: &Prefs) -> FirstRun {
        let done = prefs.get(DONE_KEY).unwrap_or(false);
        FirstRun {
            done,
            kept: done,
            writing: false,
            remembered: Remembered::new(DONE_KEY, SettingsFile::of(prefs)),
        }
    }

    /// Whether this device finished the first run.
    pub(crate) fn done(&self) -> bool {
        self.done
    }

    /// An account is saved: finished for good. The write that keeps it, unless the file holds
    /// it or a write is running; after a failed write, the next account summary tries again.
    pub(crate) fn finish(&mut self) -> Option<Write> {
        self.done = true;
        if self.kept || self.writing {
            return None;
        }
        let write = self.remembered.remember(Value::Bool(true))?;
        self.writing = true;
        Some(write)
    }

    /// The running write landed, or did not; the one to run next.
    pub(crate) fn written(&mut self, ok: bool) -> Option<Write> {
        self.kept |= ok;
        let next = self.remembered.written(ok);
        self.writing = next.is_some();
        next
    }
}

#[cfg(test)]
mod tests {
    use rune::prefs::Prefs;

    use super::FirstRun;

    #[test]
    fn finished_once_is_finished_for_good() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut first_run = FirstRun::read(&Prefs::at(&path));
        assert!(!first_run.done());
        first_run.finish().expect("a write").run().unwrap();
        assert_eq!(first_run.written(true), None);
        assert!(first_run.finish().is_none(), "finished already");
        assert!(FirstRun::read(&Prefs::at(&path)).done());
    }

    #[test]
    fn a_failed_write_is_tried_again_at_the_next_summary() {
        let mut first_run = FirstRun::default();
        assert!(first_run.finish().is_some());
        assert!(first_run.finish().is_none(), "one write at a time");
        assert_eq!(first_run.written(false), None);
        assert!(first_run.done(), "this run keeps it");
        assert!(first_run.finish().is_some(), "written again");
        assert_eq!(first_run.written(true), None);
        assert!(first_run.finish().is_none(), "the file holds it");
    }
}
