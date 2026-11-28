//! The user's configuration folder (XDG Base Directory): `XDG_CONFIG_HOME`
//! when it is an absolute path, else `$HOME/.config`. Owns only finding it;
//! what lives there is each caller's.

use std::ffi::OsString;
use std::path::PathBuf;

/// The configuration folder from this process's environment; none when
/// neither variable gives an absolute path.
pub(crate) fn config_dir() -> Option<PathBuf> {
    config_dir_from(
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    )
}

/// The configuration folder from these values of `XDG_CONFIG_HOME` and
/// `HOME`. A relative value counts as none (the specification ignores it).
pub(crate) fn config_dir_from(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    xdg.map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            home.map(PathBuf::from)
                .filter(|home| home.is_absolute())
                .map(|home| home.join(".config"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_config_home_wins_and_a_relative_value_counts_as_none() {
        let dir = |xdg: Option<&str>, home: Option<&str>| {
            config_dir_from(xdg.map(OsString::from), home.map(OsString::from))
        };
        assert_eq!(dir(Some("/x"), Some("/h")), Some(PathBuf::from("/x")));
        assert_eq!(
            dir(Some("x"), Some("/h")),
            Some(PathBuf::from("/h/.config"))
        );
        assert_eq!(dir(None, Some("")), None);
        assert_eq!(dir(None, Some("h")), None);
        assert_eq!(dir(None, None), None);
    }
}
