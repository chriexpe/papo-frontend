//! The window's size and whether it was maximized, kept across launches
//! (`docs/papo-desktop.md` §7, D9c). Wayland gives no position, so none is
//! kept anywhere.
//!
//! Owns what is remembered: the last restored (not maximized, not full
//! screen) size in points, and whether the window was maximized. The window
//! system reports both together (`App::on_window_geometry`); they are
//! written once, when the window closes (to the tray or for good), not on
//! every resize step. Opening the window with them is `lib`'s.

use rune::prefs::Prefs;
use serde_json::json;

use crate::device_settings::{Remembered, SettingsFile, Write};

/// The key in this device's settings file.
const WINDOW_KEY: &str = "window";

/// What the window opens as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Opening {
    /// The restored size, in points; none for the app's default.
    pub(crate) size_pt: Option<(f32, f32)>,
    pub(crate) maximized: bool,
}

/// One report of the window system's, as `rune::WindowGeometry` carries
/// it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sample {
    /// The content size, in physical pixels.
    pub(crate) physical_px: (u32, u32),
    /// Physical pixels per point.
    pub(crate) scale: f64,
    pub(crate) maximized: bool,
    pub(crate) full_screen: bool,
}

impl Sample {
    pub(crate) fn of(geometry: rune::WindowGeometry) -> Sample {
        Sample {
            physical_px: geometry.physical_size,
            scale: geometry.scale_factor,
            maximized: geometry.maximized,
            full_screen: geometry.full_screen,
        }
    }
}

/// The window's remembered size and state.
pub(crate) struct WindowSize {
    /// What the file holds, or the window last reported.
    now: Opening,
    /// What the file holds, so an unchanged close writes nothing.
    saved: Opening,
    /// The restored size before the last restored report, and whether the
    /// last report was restored (`reported`).
    previous_size_pt: Option<(f32, f32)>,
    last_restored: bool,
    remembered: Remembered,
}

impl Default for WindowSize {
    /// Nothing remembered, kept nowhere: before the settings file is read,
    /// and in tests.
    fn default() -> WindowSize {
        WindowSize::read(&Prefs::memory())
    }
}

impl WindowSize {
    /// The size and state in `prefs`, this device's settings file; a
    /// missing or malformed value is none.
    pub(crate) fn read(prefs: &Prefs) -> WindowSize {
        let saved = opening(prefs.get::<serde_json::Value>(WINDOW_KEY).as_ref());
        WindowSize {
            now: saved,
            saved,
            previous_size_pt: saved.size_pt,
            last_restored: false,
            remembered: Remembered::new(WINDOW_KEY, SettingsFile::of(prefs)),
        }
    }

    /// What the window opens as, its size no smaller than `min_pt`.
    pub(crate) fn opening(&self, min_pt: (f32, f32)) -> Opening {
        Opening {
            size_pt: self
                .saved
                .size_pt
                .map(|(width, height)| (width.max(min_pt.0), height.max(min_pt.1))),
            maximized: self.saved.maximized,
        }
    }

    /// The window system reported `sample` (`App::on_window_geometry`). A
    /// maximized or full-screen size is the screen's, so only a restored
    /// one is kept, and a window without a size (minimised) keeps the last.
    /// Full screen keeps the maximized state from before it, which is what
    /// leaving it returns to.
    ///
    /// A restored report just before a maximize or full screen that already
    /// carries the screen's size is taken back: X11 reports the size and the
    /// state in two round trips, so the size can arrive first.
    pub(crate) fn reported(&mut self, sample: Sample) {
        if sample.maximized || sample.full_screen {
            let screen_pt = logical_size(sample.physical_px, sample.scale);
            if self.last_restored && screen_pt.is_some() && self.now.size_pt == screen_pt {
                self.now.size_pt = self.previous_size_pt;
            }
            self.last_restored = false;
            if !sample.full_screen {
                self.now.maximized = true;
            }
            return;
        }
        self.now.maximized = false;
        if let Some(size_pt) = logical_size(sample.physical_px, sample.scale) {
            self.previous_size_pt = self.now.size_pt;
            self.now.size_pt = Some(size_pt);
            self.last_restored = true;
        }
    }

    /// The window closes: the write that keeps what it last reported,
    /// unless nothing changed or a write is running (it then follows that
    /// one).
    pub(crate) fn closing(&mut self) -> Option<Write> {
        if self.now == self.saved {
            return None;
        }
        self.saved = self.now;
        self.remembered.remember(value(self.now))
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

/// A content size of `physical_px` at `scale`, in points; none while it
/// has none.
fn logical_size(physical_px: (u32, u32), scale: f64) -> Option<(f32, f32)> {
    let (width_px, height_px) = physical_px;
    // A NaN scale is no scale either.
    if width_px == 0 || height_px == 0 || scale.is_nan() || scale <= 0.0 {
        return None;
    }
    let points = |px: u32| f64::from(px) / scale;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a window's size in points is far within f32"
    )]
    let size_pt = (points(width_px) as f32, points(height_px) as f32);
    Some(size_pt)
}

/// The stored value: `{"width_pt", "height_pt", "maximized"}`.
fn value(opening: Opening) -> serde_json::Value {
    match opening.size_pt {
        Some((width, height)) => json!({
            "width_pt": width,
            "height_pt": height,
            "maximized": opening.maximized,
        }),
        None => json!({ "maximized": opening.maximized }),
    }
}

/// What a stored value says; a malformed or out-of-range size is none.
fn opening(value: Option<&serde_json::Value>) -> Opening {
    let number = |key: &str| {
        value
            .and_then(|value| value.get(key))
            .and_then(serde_json::Value::as_f64)
    };
    let size_pt = match (number("width_pt"), number("height_pt")) {
        (Some(width), Some(height)) => size_in_range(width, height),
        _ => None,
    };
    let maximized = value
        .and_then(|value| value.get("maximized"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    Opening { size_pt, maximized }
}

/// The largest side kept, in points: beyond any screen, so a corrupt value
/// can't open a window the compositor refuses.
const MAX_SIDE_PT: f64 = 16_384.0;

fn size_in_range(width: f64, height: f64) -> Option<(f32, f32)> {
    let kept =
        |value: f64| (value.is_finite() && value > 0.0 && value <= MAX_SIDE_PT).then_some(value);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "checked to at most MAX_SIDE_PT"
    )]
    let size = (kept(width)? as f32, kept(height)? as f32);
    Some(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(physical_px: (u32, u32), scale: f64) -> Sample {
        Sample {
            physical_px,
            scale,
            maximized: false,
            full_screen: false,
        }
    }

    #[test]
    fn the_restored_size_and_the_maximized_state_are_read_back_next_launch() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut size = WindowSize::read(&Prefs::at(&path));
        assert_eq!(
            size.opening((360.0, 400.0)),
            Opening {
                size_pt: None,
                maximized: false
            }
        );
        size.reported(sample((2400, 1600), 2.0));
        // Maximized: the screen's size is not the window's own.
        size.reported(Sample {
            maximized: true,
            ..sample((5120, 2880), 2.0)
        });
        size.closing().expect("a write").run().unwrap();
        assert_eq!(size.written(true), None);
        let again = WindowSize::read(&Prefs::at(&path));
        assert_eq!(
            again.opening((360.0, 400.0)),
            Opening {
                size_pt: Some((1200.0, 800.0)),
                maximized: true
            }
        );
    }

    #[test]
    fn the_report_just_before_a_maximize_is_taken_back() {
        let mut size = WindowSize::default();
        size.reported(sample((1000, 700), 1.0));
        // X11: the screen's size arrives before the maximized state.
        size.reported(sample((3840, 2160), 1.0));
        size.reported(Sample {
            maximized: true,
            ..sample((3840, 2160), 1.0)
        });
        size.closing();
        assert_eq!(
            size.opening((360.0, 400.0)),
            Opening {
                size_pt: Some((1000.0, 700.0)),
                maximized: true
            }
        );
    }

    #[test]
    fn full_screen_keeps_neither_its_size_nor_a_change_of_the_maximized_state() {
        let mut size = WindowSize::default();
        size.reported(Sample {
            maximized: true,
            ..sample((1000, 700), 1.0)
        });
        size.reported(Sample {
            full_screen: true,
            ..sample((3840, 2160), 1.0)
        });
        size.closing();
        assert_eq!(
            size.opening((360.0, 400.0)),
            Opening {
                size_pt: None,
                maximized: true
            },
            "it reopens maximized, as leaving full screen would"
        );
    }

    #[test]
    fn an_unchanged_close_writes_nothing_and_a_small_size_opens_at_the_minimum() {
        let mut size = WindowSize::default();
        assert!(size.closing().is_none(), "nothing changed");
        size.reported(sample((200, 100), 1.0));
        size.reported(sample((0, 0), 1.0));
        assert!(size.closing().is_some());
        assert_eq!(size.opening((360.0, 400.0)).size_pt, Some((360.0, 400.0)));
    }

    #[test]
    fn a_malformed_value_is_none() {
        for value in [
            json!({"width_pt": "wide", "height_pt": 700}),
            json!({"width_pt": -1, "height_pt": 700}),
            json!({"width_pt": 1e9, "height_pt": 700}),
            json!(true),
        ] {
            assert_eq!(opening(Some(&value)).size_pt, None, "{value}");
        }
    }
}
