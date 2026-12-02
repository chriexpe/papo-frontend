//! The call layouts chosen on this device (`call_arrangement`): one for the stage (the call
//! channel's and Show the call here's) and one for the call viewer, Automatic until chosen. In
//! this device's settings file through `rune::prefs`: read at launch, saved on each choice.
//!
//! Owns the choices and where they are kept; what they do is `call_arrangement`'s.

use rune::prefs::Prefs;
use serde_json::{Map, Value};

use crate::call_arrangement::CallLayout;
use crate::device_settings::{Remembered, SettingsFile, Write};

/// The choices, as `{ "stage": "<layout>", "viewer": "<layout>" }`.
const LAYOUTS_KEY: &str = "call_layouts";
const STAGE: &str = "stage";
const VIEWER: &str = "viewer";

/// Where a layout is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutSurface {
    /// The call channel's stage, and Show the call here.
    Stage,
    /// The call viewer.
    Viewer,
}

/// The layouts chosen, and where they are saved.
pub(crate) struct CallLayouts {
    stage: CallLayout,
    viewer: CallLayout,
    remembered: Remembered,
}

impl Default for CallLayouts {
    /// Automatic, kept nowhere: before the settings file is read, and in tests.
    fn default() -> CallLayouts {
        CallLayouts::read(&Prefs::memory())
    }
}

impl CallLayouts {
    /// The choices in `prefs`, this device's settings file; one missing or unknown is
    /// Automatic.
    pub(crate) fn read(prefs: &Prefs) -> CallLayouts {
        let saved = prefs.get::<Value>(LAYOUTS_KEY);
        let named = |surface: &str| {
            saved
                .as_ref()
                .and_then(|saved| saved.get(surface))
                .and_then(Value::as_str)
                .map_or(CallLayout::Automatic, CallLayout::named)
        };
        CallLayouts {
            // The picture alone is the viewer's: a stage saved so reads as Automatic.
            stage: match named(STAGE) {
                CallLayout::Alone => CallLayout::Automatic,
                layout => layout,
            },
            viewer: named(VIEWER),
            remembered: Remembered::new(LAYOUTS_KEY, SettingsFile::of(prefs)),
        }
    }

    /// The layout chosen for `surface`.
    pub(crate) fn get(&self, surface: LayoutSurface) -> CallLayout {
        match surface {
            LayoutSurface::Stage => self.stage,
            LayoutSurface::Viewer => self.viewer,
        }
    }

    /// `layout` is chosen for `surface`; the write that saves it, unless one is running (it
    /// then follows). A failed save keeps it for this run.
    pub(crate) fn choose(&mut self, surface: LayoutSurface, layout: CallLayout) -> Option<Write> {
        match surface {
            LayoutSurface::Stage => self.stage = layout,
            LayoutSurface::Viewer => self.viewer = layout,
        }
        let mut saved = Map::new();
        saved.insert(STAGE.to_owned(), Value::from(self.stage.name()));
        saved.insert(VIEWER.to_owned(), Value::from(self.viewer.name()));
        self.remembered.remember(Value::Object(saved))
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

#[cfg(test)]
mod tests {
    use rune::prefs::Prefs;

    use super::{CallLayouts, LayoutSurface};
    use crate::call_arrangement::CallLayout;

    #[test]
    fn each_surface_s_layout_is_automatic_until_chosen_and_read_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut layouts = CallLayouts::read(&Prefs::at(&path));
        assert_eq!(layouts.get(LayoutSurface::Stage), CallLayout::Automatic);
        layouts
            .choose(LayoutSurface::Viewer, CallLayout::Alone)
            .expect("a write")
            .run()
            .unwrap();
        assert_eq!(layouts.written(true), None);
        let again = CallLayouts::read(&Prefs::at(&path));
        assert_eq!(again.get(LayoutSurface::Viewer), CallLayout::Alone);
        assert_eq!(again.get(LayoutSurface::Stage), CallLayout::Automatic);
    }
}
