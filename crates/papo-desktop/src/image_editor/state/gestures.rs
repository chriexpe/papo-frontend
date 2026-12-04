//! The stage's gestures on an editor: the arrows, + / −, 0 and R, a drag
//! that moves the picture or a Free frame's corner, and the wheel's zoom.

use rune::{Key, KeyEvent};

use super::{Editor, Gesture};
use crate::image_editor::crop::Corner;

/// A wheel notch or + / − zooms by this much.
const ZOOM_STEP: f32 = 1.1;
/// How far a precise wheel (a trackpad) moves for one zoom step, in points.
const WHEEL_STEP_PT: f32 = 40.0;
/// An arrow moves the picture this far, in points; with ⇧, 1.
const ARROW_STEP_PT: (f32, f32) = (10.0, 1.0);

impl Editor {
    /// A key on the stage. Returns whether it was taken.
    pub(crate) fn stage_key(&mut self, key: &KeyEvent) -> bool {
        // Shortcuts with Ctrl, Alt or the logo key are the app's.
        if key.mods.ctrl || key.mods.alt || key.mods.logo {
            return false;
        }
        let Some(crop) = &mut self.crop else {
            return false;
        };
        let step = if key.mods.shift {
            ARROW_STEP_PT.1
        } else {
            ARROW_STEP_PT.0
        };
        match &key.key {
            Key::Left => crop.pan(-step, 0.0),
            Key::Right => crop.pan(step, 0.0),
            Key::Up => crop.pan(0.0, -step),
            Key::Down => crop.pan(0.0, step),
            Key::Text(text) => match text.as_str() {
                "+" | "=" => crop.set_zoom(crop.zoom * ZOOM_STEP),
                "-" => crop.set_zoom(crop.zoom / ZOOM_STEP),
                "0" => crop.reset(),
                "r" | "R" => crop.rotate(),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// A press on the stage at `at` (stage points), on `corner` when it hit
    /// a Free frame's handle.
    pub(crate) fn press(&mut self, at: (f32, f32), corner: Option<Corner>) {
        let Some(crop) = &self.crop else {
            return;
        };
        self.gesture = match corner {
            Some(corner) => Gesture::Resizing {
                corner,
                start: crop.frame(),
            },
            None => Gesture::Panning { last: at },
        };
    }

    /// The pointer moved to `at`, `moved` from where the press began.
    pub(crate) fn drag(&mut self, at: (f32, f32), moved: (f32, f32)) {
        let Some(crop) = &mut self.crop else {
            return;
        };
        match self.gesture {
            Gesture::Idle => {}
            Gesture::Panning { last } => {
                crop.pan(at.0 - last.0, at.1 - last.1);
                self.gesture = Gesture::Panning { last: at };
            }
            Gesture::Resizing { corner, start } => crop.resize(corner, start, moved.0, moved.1),
        }
    }

    /// The press ended.
    pub(crate) fn release(&mut self) {
        self.gesture = Gesture::Idle;
    }

    /// The wheel over the stage: up zooms in.
    /// `dy` points of wheel over the stage (positive zooms in): a notch is
    /// one step; a `precise` stream (a trackpad) zooms by how far it moved.
    pub(crate) fn wheel(&mut self, dy: f32, precise: bool) {
        let Some(crop) = &mut self.crop else {
            return;
        };
        if dy == 0.0 || !dy.is_finite() {
            return;
        }
        let steps = if precise {
            dy / WHEEL_STEP_PT
        } else {
            dy.signum()
        };
        crop.set_zoom(crop.zoom * ZOOM_STEP.powf(steps));
    }
}
