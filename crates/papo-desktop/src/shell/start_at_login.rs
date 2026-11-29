//! Start at login from the shell's side (`docs/design.md` §8, General ›
//! System): the row's value, and flipping it through `autostart` (the
//! Background portal inside Flatpak, the XDG autostart entry outside),
//! the row showing what was asked until the answer comes. While the portal
//! asks the person the row says it waits; when they say no it says so
//! until the next change.
//!
//! Inside Flatpak the portal's answer is kept with the General settings
//! (`at_login_granted`), since the sandbox can't read the entry the portal
//! wrote; a failed write of it takes the row back with the store. Outside,
//! the entry is read when the app starts and after each change.

use rune::Tx;

use super::Shell;
use crate::autostart::{self, Place};
use crate::settings::rows::AtLoginNote;
use crate::settings::{RowId, Target};

/// Start at login as the shell holds it.
#[derive(Default)]
pub(crate) struct AtLogin {
    /// Where it is set; none where it can't be.
    place: Option<Place>,
    /// Outside Flatpak, whether the entry starts Papo, as last read.
    entry_enabled: bool,
    /// The value a change on its way asked for: the row shows it, and
    /// flips wait for the answer.
    asking: Option<bool>,
    /// The person declined the portal's request to turn it on; cleared by
    /// the next change.
    declined: bool,
}

impl Shell {
    /// Reads where Start at login is set and whether it is on
    /// (`Shell::setup`).
    pub(crate) fn read_start_at_login(&mut self) {
        let place = autostart::place();
        let entry_enabled = match &place {
            Some(Place::Entry(path)) => autostart::entry_enabled(path),
            Some(Place::Portal) | None => false,
        };
        self.at_login = AtLogin {
            place,
            entry_enabled,
            asking: None,
            declined: false,
        };
    }

    /// Start at login's row value; none where it can't be set.
    pub(crate) fn start_at_login(&self) -> Option<bool> {
        let place = self.at_login.place.as_ref()?;
        if let Some(asked) = self.at_login.asking {
            return Some(asked);
        }
        match place {
            Place::Portal => Some(self.general.settings().at_login_granted),
            Place::Entry(_) => Some(self.at_login.entry_enabled),
        }
    }

    /// The line under Start at login's row: the portal is asking the
    /// person to allow it, or they said no. Turning it off asks nothing, and
    /// an entry's write answers at once, so neither has a line.
    pub(crate) fn start_at_login_note(&self) -> Option<AtLoginNote> {
        if self.at_login.place != Some(Place::Portal) {
            return None;
        }
        if self.at_login.asking == Some(true) {
            return Some(AtLoginNote::Waiting);
        }
        self.at_login.declined.then_some(AtLoginNote::Declined)
    }

    /// Start at login flipped to `on`; the row shows what holds once the
    /// change lands (the portal may ask the person, who may say no). It
    /// runs on the SDK's runtime, which the exit fence does not wait for:
    /// an unanswered portal dialog never holds up quitting.
    pub(crate) fn set_start_at_login(&mut self, on: bool) {
        let Some(place) = self.at_login.place.clone() else {
            return;
        };
        if self.at_login.asking.is_some() {
            return;
        }
        self.at_login.declined = false;
        let Some(sdk) = &self.sdk else {
            // Nothing to run it on: the row says it did not change.
            if let Some(panel) = self.settings.as_mut() {
                panel.saved(RowId::StartAtLogin, Target::StartAtLogin(on), false);
            }
            return;
        };
        self.at_login.asking = Some(on);
        let updates = sdk.updates();
        sdk.run(move |_client| async move {
            let done = autostart::set(&place, on).await;
            if let Err(error) = &done {
                log::warn!("starting at login was not changed: {error}");
            }
            updates.send_tx(move |shell, tx| {
                shell.start_at_login_set(on, done.ok(), tx);
                true
            });
        });
    }

    /// The change to `asked` landed with what holds now, or failed (none).
    fn start_at_login_set(&mut self, asked: bool, holds: Option<bool>, tx: &mut Tx) {
        self.at_login.asking = None;
        // Only the portal can answer a request to turn it on with off: the
        // person said no.
        self.at_login.declined =
            self.at_login.place == Some(Place::Portal) && asked && holds == Some(false);
        if let Some(panel) = self.settings.as_mut() {
            panel.saved(
                RowId::StartAtLogin,
                Target::StartAtLogin(asked),
                holds.is_some(),
            );
        }
        let Some(on) = holds else {
            return;
        };
        match self.at_login.place {
            Some(Place::Entry(_)) => self.at_login.entry_enabled = on,
            Some(Place::Portal) if self.general.settings().at_login_granted != on => {
                let mut settings = self.general.settings().clone();
                settings.at_login_granted = on;
                // Its row hears if the write fails, and the store goes back.
                self.set_general(settings, Some(RowId::StartAtLogin), tx);
            }
            Some(Place::Portal) | None => {}
        }
    }

    /// Where Start at login is set, for a headless test: an entry of the
    /// test's own.
    #[cfg(test)]
    pub(crate) fn start_at_login_in(&mut self, path: std::path::PathBuf) {
        self.at_login = AtLogin {
            entry_enabled: autostart::entry_enabled(&path),
            place: Some(Place::Entry(path)),
            asking: None,
            declined: false,
        };
    }

    /// Start at login through the portal for a headless test, a request to
    /// set it `on` on its way, as `set_start_at_login` leaves it.
    #[cfg(test)]
    pub(crate) fn start_at_login_asking_portal(&mut self, on: bool) {
        self.at_login = AtLogin {
            place: Some(Place::Portal),
            entry_enabled: false,
            asking: Some(on),
            declined: false,
        };
    }

    /// The portal's answer for a headless test: what holds now.
    #[cfg(test)]
    pub(crate) fn start_at_login_portal_answered(&mut self, holds: bool, tx: &mut Tx) {
        let Some(asked) = self.at_login.asking else {
            return;
        };
        self.start_at_login_set(asked, Some(holds), tx);
    }

    /// The change for a headless test, without the SDK runtime: as it lands.
    #[cfg(test)]
    pub(crate) fn set_start_at_login_now(&mut self, on: bool, tx: &mut Tx) {
        let Some(place) = self.at_login.place.clone() else {
            return;
        };
        let holds = block_on(autostart::set(&place, on)).ok();
        self.start_at_login_set(on, holds, tx);
    }
}

/// Runs an entry write to its end: it never waits on anything.
#[cfg(test)]
fn block_on<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime for the test")
        .block_on(future)
}
