//! Whether Papo runs inside a Flatpak sandbox, where the host's devices and files are reached
//! through portals only.

use std::path::Path;

/// Flatpak's own mark inside every sandbox: an environment variable can be inherited outside one,
/// this file can't.
pub(crate) fn in_flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}
