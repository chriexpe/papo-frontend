//! The General settings (`docs/design.md` §8, General): the interface's
//! language (the system's, or one of the app's own), whether a link to a
//! host that is not trusted asks first, and whether new attachments start
//! anonymized (shown under Privacy and security, §14.10), where Save puts
//! media (§14.6), whether closing hides to the tray and a start at login
//! opens hidden (General › System), and whether the tray counts
//! (Notifications › Tray counter). All are this device's. The trusted
//! domains are `links`' own list.
//!
//! Owns the values, their defaults and their keys in this device's
//! settings file. A change shows at once and is written off the UI thread;
//! a failed write takes the settings back to what the file holds. Putting
//! a language into effect is `strings`'.

use std::path::PathBuf;

use rune::prefs::Prefs;
use serde_json::{Value, json};

use crate::device_settings::{SettingsFile, Stored, Write};
use crate::strings;

/// "Language": `system`, or a locale's id (`en-US`, `pt-BR`).
const LANGUAGE_KEY: &str = "language";
/// The language key's value for the system's language.
const SYSTEM_LANGUAGE: &str = "system";
/// "Confirm external links".
const CONFIRM_LINKS_KEY: &str = "confirm_links";
/// "Anonymize new attachments".
const ANONYMIZE_NEW_KEY: &str = "anonymize_new_attachments";
/// "Save media to": an absolute folder, or absent for the system's Downloads.
const SAVE_MEDIA_TO_KEY: &str = "save_media_to";
/// General › System › "Close to tray".
const CLOSE_TO_TRAY_KEY: &str = "close_to_tray";
/// Notifications › "Tray counter".
const TRAY_COUNTER_KEY: &str = "tray_counter";
/// General › System › "Start in the tray".
const START_IN_TRAY_KEY: &str = "start_in_tray";
/// Inside Flatpak, what the Background portal last granted for "Start at
/// login": the sandbox can't read the autostart entry the portal wrote.
const AT_LOGIN_GRANTED_KEY: &str = "start_at_login_granted";

/// Which language the interface speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Language {
    /// The supported language closest to the system's, else English.
    System,
    /// One of the app's locales, by its id.
    Locale(&'static str),
}

/// Everything the General page holds.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent device switches, each its own row"
)]
pub(crate) struct GeneralSettings {
    pub(crate) language: Language,
    /// A link to a host that is neither the server's nor trusted asks
    /// before it opens; off, every link opens at once.
    pub(crate) confirm_links: bool,
    /// A new attachment starts with Anonymize on where the SDK can clean
    /// it; off, it starts off.
    pub(crate) anonymize_new: bool,
    /// The folder Save puts media in; none for the system's Downloads.
    pub(crate) save_media_to: Option<PathBuf>,
    /// Closing the window hides it to the tray, while a tray shows the
    /// app's icon; off, or without a tray, closing quits.
    pub(crate) close_to_tray: bool,
    /// The tray's icon carries the unread count (Notifications' row).
    pub(crate) tray_counter: bool,
    /// A start at login opens hidden in the tray, while a tray shows the
    /// icon.
    pub(crate) start_in_tray: bool,
    /// Inside Flatpak, whether the Background portal starts Papo at login,
    /// as it last answered. Outside, the autostart entry says, and this is
    /// unused.
    pub(crate) at_login_granted: bool,
}

impl GeneralSettings {
    /// The folder Save puts media in now: the chosen one, else the system's Downloads.
    pub(crate) fn media_folder(&self) -> Option<PathBuf> {
        self.save_media_to
            .clone()
            .or_else(crate::save_folder::downloads_folder)
    }
}

impl Default for GeneralSettings {
    /// The system's language, links ask first, and attachments go as they
    /// are.
    fn default() -> GeneralSettings {
        GeneralSettings {
            language: Language::System,
            confirm_links: true,
            anonymize_new: false,
            save_media_to: None,
            close_to_tray: true,
            tray_counter: true,
            start_in_tray: true,
            at_login_granted: false,
        }
    }
}

/// The General settings and where they are saved.
pub(crate) struct GeneralStore {
    stored: Stored<GeneralSettings>,
    file: SettingsFile,
}

impl Default for GeneralStore {
    /// The defaults, kept nowhere: before the settings file is read, and in
    /// tests.
    fn default() -> GeneralStore {
        GeneralStore::read(&Prefs::memory())
    }
}

impl GeneralStore {
    /// The settings in `prefs`, this device's settings file; a missing or
    /// unreadable value, or a language the app no longer has, takes its
    /// default.
    pub(crate) fn read(prefs: &Prefs) -> GeneralStore {
        let defaults = GeneralSettings::default();
        let language = prefs
            .get::<String>(LANGUAGE_KEY)
            .and_then(|id| strings::locale_id(&id))
            .map_or(defaults.language, Language::Locale);
        let settings = GeneralSettings {
            language,
            confirm_links: prefs
                .get(CONFIRM_LINKS_KEY)
                .unwrap_or(defaults.confirm_links),
            anonymize_new: prefs
                .get(ANONYMIZE_NEW_KEY)
                .unwrap_or(defaults.anonymize_new),
            save_media_to: prefs
                .get::<String>(SAVE_MEDIA_TO_KEY)
                .map(PathBuf::from)
                .filter(|folder| folder.is_absolute()),
            close_to_tray: prefs
                .get(CLOSE_TO_TRAY_KEY)
                .unwrap_or(defaults.close_to_tray),
            tray_counter: prefs.get(TRAY_COUNTER_KEY).unwrap_or(defaults.tray_counter),
            start_in_tray: prefs
                .get(START_IN_TRAY_KEY)
                .unwrap_or(defaults.start_in_tray),
            at_login_granted: prefs
                .get(AT_LOGIN_GRANTED_KEY)
                .unwrap_or(defaults.at_login_granted),
        };
        GeneralStore {
            stored: Stored::new(settings),
            file: SettingsFile::of(prefs),
        }
    }

    /// The settings that apply now.
    pub(crate) fn settings(&self) -> &GeneralSettings {
        self.stored.shown()
    }

    /// Shows `settings` at once; the settings to write now, unless a write
    /// is running (they then follow it) or nothing changed.
    pub(crate) fn change(&mut self, settings: GeneralSettings) -> Option<GeneralSettings> {
        self.stored.change(settings)
    }

    /// The write of `settings` landed (`ok`) or did not, which takes them
    /// back to what the file holds; the settings to write next.
    pub(crate) fn written(
        &mut self,
        settings: GeneralSettings,
        ok: bool,
    ) -> Option<GeneralSettings> {
        self.stored.written(settings, ok)
    }

    /// The write of the change waiting behind the running one, if any.
    pub(crate) fn pending_write(&self) -> Option<Write> {
        self.stored
            .pending()
            .map(|settings| self.file.write(entries(settings)))
    }

    /// The write that saves `settings`: the keys that differ from what the
    /// file holds.
    pub(crate) fn write_of(&self, settings: &GeneralSettings) -> Write {
        let saved = entries(self.stored.saved());
        let entries = entries(settings)
            .into_iter()
            .filter(|entry| !saved.contains(entry))
            .collect();
        self.file.write(entries)
    }
}

/// Every key of `settings`, with its value.
fn entries(settings: &GeneralSettings) -> Vec<(&'static str, Value)> {
    let language = match settings.language {
        Language::System => SYSTEM_LANGUAGE,
        Language::Locale(id) => id,
    };
    vec![
        (LANGUAGE_KEY, json!(language)),
        (CONFIRM_LINKS_KEY, json!(settings.confirm_links)),
        (ANONYMIZE_NEW_KEY, json!(settings.anonymize_new)),
        (
            SAVE_MEDIA_TO_KEY,
            json!(
                settings
                    .save_media_to
                    .as_ref()
                    .map(|folder| folder.to_string_lossy())
            ),
        ),
        (CLOSE_TO_TRAY_KEY, json!(settings.close_to_tray)),
        (TRAY_COUNTER_KEY, json!(settings.tray_counter)),
        (START_IN_TRAY_KEY, json!(settings.start_in_tray)),
        (AT_LOGIN_GRANTED_KEY, json!(settings.at_login_granted)),
    ]
}

#[cfg(test)]
mod tests {
    use rune::prefs::Prefs;

    use super::{ANONYMIZE_NEW_KEY, CONFIRM_LINKS_KEY, GeneralStore, LANGUAGE_KEY, Language};

    #[test]
    fn missing_settings_follow_the_system_and_ask_before_links() {
        let store = GeneralStore::read(&Prefs::memory());
        assert_eq!(store.settings().language, Language::System);
        assert!(store.settings().confirm_links);
        assert!(!store.settings().anonymize_new);
    }

    #[test]
    fn a_language_the_app_has_is_read_and_one_it_lacks_is_the_system() {
        let mut prefs = Prefs::memory();
        prefs.set(LANGUAGE_KEY, "pt-BR").unwrap();
        assert_eq!(
            GeneralStore::read(&prefs).settings().language,
            Language::Locale("pt-BR")
        );
        prefs.set(LANGUAGE_KEY, "tlh").unwrap();
        assert_eq!(
            GeneralStore::read(&prefs).settings().language,
            Language::System
        );
        prefs.set(LANGUAGE_KEY, "system").unwrap();
        assert_eq!(
            GeneralStore::read(&prefs).settings().language,
            Language::System
        );
    }

    #[test]
    fn closing_while_a_setting_returns_to_its_original_value_keeps_the_latest_choice() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut store = GeneralStore::read(&Prefs::at(&path));
        let initial = store.settings().clone();
        let mut changed = initial.clone();
        changed.confirm_links = !initial.confirm_links;
        let saving = store.change(changed).unwrap();
        let older = store.write_of(&saving);
        assert!(store.change(initial.clone()).is_none());
        store.pending_write().unwrap().run().unwrap();
        older.run().unwrap();
        assert_eq!(GeneralStore::read(&Prefs::at(&path)).settings(), &initial);
    }

    #[test]
    fn a_change_is_written_and_read_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut store = GeneralStore::read(&Prefs::at(&path));
        let mut changed = store.settings().clone();
        changed.language = Language::Locale("en-US");
        changed.save_media_to = Some("/data/papo".into());
        changed.confirm_links = false;
        changed.anonymize_new = true;
        let written = store.change(changed.clone()).expect("a write");
        store.write_of(&written).run().unwrap();
        assert_eq!(store.written(written, true), None);
        assert_eq!(Prefs::at(&path).get::<bool>(CONFIRM_LINKS_KEY), Some(false));
        assert_eq!(Prefs::at(&path).get::<bool>(ANONYMIZE_NEW_KEY), Some(true));
        assert_eq!(*GeneralStore::read(&Prefs::at(&path)).settings(), changed);
    }
}
