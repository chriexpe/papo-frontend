//! The XDG autostart entry outside Flatpak:
//! `<config>/autostart/io.github.chriexpe.Papo.desktop`, starting this
//! binary with `--at-login`.
//!
//! Owns its path and text, writing it whole or removing it, and reading
//! whether it is enabled. A desktop's autostart settings may keep the file
//! but turn it off (`Hidden=true`, `X-GNOME-Autostart-enabled=false`).

use std::path::{Path, PathBuf};

use super::{AT_LOGIN_ARG, AutostartError};
use crate::window::APP_ID;

/// The entry's path under the configuration folder `config`.
pub(super) fn path_in(config: &Path) -> PathBuf {
    config.join("autostart").join(format!("{APP_ID}.desktop"))
}

/// Whether the entry at `path` is there and turned on.
pub(super) fn enabled(path: &Path) -> bool {
    match std::fs::read_to_string(path) {
        Ok(text) => text_enabled(&text),
        Err(_) => false,
    }
}

/// Whether entry `text` is turned on: its `[Desktop Entry]` group neither
/// hidden nor disabled for GNOME.
fn text_enabled(text: &str) -> bool {
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let off = (key == "Hidden" && value == "true")
            || (key == "X-GNOME-Autostart-enabled" && value == "false");
        if off {
            return false;
        }
    }
    true
}

/// Writes the entry (whole, through a renamed temporary file) or removes it.
pub(super) fn set(path: &Path, on: bool) -> Result<(), AutostartError> {
    if !on {
        return match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        };
    }
    let exe = live_path(std::env::current_exe()?);
    let text = text(&exe, crate::strings::window_title())?;
    let folder = path.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "the entry has no folder")
    })?;
    std::fs::create_dir_all(folder)?;
    let temporary = folder.join(format!(".{APP_ID}.desktop.new"));
    let written = write_then_rename(&temporary, path, &text);
    if written.is_err() {
        // Best effort: a leftover temporary file is replaced next time.
        let _ = std::fs::remove_file(&temporary);
    }
    written.map_err(AutostartError::from)
}

fn write_then_rename(temporary: &Path, path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut file = std::fs::File::create(temporary)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(temporary, path)
}

/// `exe` as it will be found at the next login. Linux names a binary that
/// was replaced while running "… (deleted)"; the new one sits at the path.
fn live_path(exe: PathBuf) -> PathBuf {
    match exe
        .to_str()
        .and_then(|text| text.strip_suffix(" (deleted)"))
    {
        Some(live) => PathBuf::from(live),
        None => exe,
    }
}

/// The entry that starts `exe` at login, named `name`.
fn text(exe: &Path, name: &str) -> Result<String, AutostartError> {
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={name}\nIcon={APP_ID}\nExec={} {AT_LOGIN_ARG}\nX-GNOME-Autostart-enabled=true\n",
        exec_argument(exe)?
    ))
}

/// `exe` as an `Exec` key's argument (Desktop Entry specification), in two
/// layers:
///
/// 1. The argument: quoted when it holds a reserved character, with `"`,
///    `` ` ``, `$` and `\` escaped inside the quotes, and `%` doubled
///    (field codes).
/// 2. The key's value, a string: each `\` written as `\\`.
///
/// A path that is not UTF-8 or holds a control character can't be written.
fn exec_argument(exe: &Path) -> Result<String, AutostartError> {
    let text = exe.to_str().ok_or(AutostartError::UnwritablePath)?;
    if text.chars().any(char::is_control) {
        return Err(AutostartError::UnwritablePath);
    }
    let reserved = |c: char| " \"'\\><~|&;$*?#()`".contains(c);
    let quoted = text.chars().any(reserved);
    let mut argument = String::new();
    if quoted {
        argument.push('"');
    }
    for c in text.chars() {
        if quoted && matches!(c, '"' | '`' | '$' | '\\') {
            argument.push('\\');
        }
        if c == '%' {
            argument.push('%');
        }
        argument.push(c);
    }
    if quoted {
        argument.push('"');
    }
    Ok(argument.replace('\\', "\\\\"))
}

#[cfg(test)]
mod tests {
    //! The entry, written into a folder of the test's own.

    use super::*;

    fn argument(path: &str) -> String {
        exec_argument(Path::new(path)).unwrap()
    }

    #[test]
    fn the_entry_starts_this_binary_at_login() {
        let text = text(Path::new("/usr/bin/papo-desktop"), "Papo").unwrap();
        assert!(
            text.contains("\nExec=/usr/bin/papo-desktop --at-login\n"),
            "{text}"
        );
        assert!(text.starts_with("[Desktop Entry]\nType=Application\nName=Papo\n"));
    }

    #[test]
    fn exec_quotes_reserved_characters_and_escapes_twice_as_the_spec_says() {
        assert_eq!(argument("/opt/My Apps/papo"), "\"/opt/My Apps/papo\"");
        // The spec's own examples: `$` is `\\$` and a backslash four.
        assert_eq!(argument("/opt/a$b"), "\"/opt/a\\\\$b\"");
        assert_eq!(argument("/opt/a\\b"), "\"/opt/a\\\\\\\\b\"");
        assert_eq!(argument("/opt/100%/papo"), "/opt/100%%/papo");
        assert!(exec_argument(Path::new("/opt/a\nb")).is_err());
    }

    #[test]
    fn a_binary_replaced_while_running_is_started_from_its_path() {
        assert_eq!(
            live_path(PathBuf::from("/usr/bin/papo-desktop (deleted)")),
            PathBuf::from("/usr/bin/papo-desktop")
        );
        assert_eq!(live_path(PathBuf::from("/a/b")), PathBuf::from("/a/b"));
    }

    #[test]
    fn turning_it_on_writes_the_entry_and_off_removes_it() {
        let config = tempfile::tempdir().unwrap();
        let path = path_in(config.path());
        set(&path, true).unwrap();
        assert!(enabled(&path));
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains(AT_LOGIN_ARG)
        );
        let leftovers = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(leftovers, 1, "no temporary file stays");
        set(&path, false).unwrap();
        assert!(!enabled(&path));
        // Off again is nothing to remove, not a failure.
        set(&path, false).unwrap();
    }

    #[test]
    fn an_entry_the_desktop_turned_off_reads_as_off() {
        let on = "[Desktop Entry]\nExec=papo\n";
        assert!(text_enabled(on));
        assert!(!text_enabled("[Desktop Entry]\nHidden=true\n"));
        assert!(!text_enabled(
            "[Desktop Entry]\nX-GNOME-Autostart-enabled=false\n"
        ));
        // Another group's keys are not the entry's.
        assert!(text_enabled(
            "[Desktop Entry]\nExec=papo\n[Desktop Action x]\nHidden=true\n"
        ));
    }
}
