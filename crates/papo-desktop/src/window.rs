//! The main window's identity and geometry: its id, its first and
//! smallest sizes. What it reopens as is `window_size`'s.

use rune::AppSpec;

use crate::shell::{self, Shell};
use crate::{fonts, strings};

/// The application id the desktop sees (Wayland `app_id`, X11 `WM_CLASS`).
/// It names the `.desktop` file, the icon and the Flatpak.
pub(crate) const APP_ID: &str = "io.github.chriexpe.Papo";

/// The window's size the first time it opens, in points.
const INITIAL_SIZE_PT: (f32, f32) = (1000.0, 700.0);
/// The smallest window, in points: 360 wide leaves room for the collapsed
/// server pill.
pub(crate) const MIN_SIZE_PT: (f32, f32) = (360.0, 400.0);

/// The main window, opening at `size_pt` (the remembered size,
/// `window_size`), else the first launch's.
pub(crate) fn spec(size_pt: Option<(f32, f32)>) -> AppSpec<Shell> {
    AppSpec {
        min_size: Some(MIN_SIZE_PT),
        setup: Some(Shell::setup),
        poll: Some(Shell::poll),
        on_key: Some(Shell::on_key),
        fonts: fonts::FONTS,
        families: fonts::FAMILIES,
        ..AppSpec::new(
            strings::window_title(),
            size_pt.unwrap_or(INITIAL_SIZE_PT),
            Shell::default,
            shell::view,
        )
    }
}
