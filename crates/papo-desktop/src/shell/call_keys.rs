//! The shell's side of the call's keys (`call_keys`): what feeds them (the window root's and
//! every modal's key handlers, the window's own `on_key` when nothing has the focus and for
//! modifier keys alone, losing the keyboard), when push to talk is armed, and binding the key
//! the Push to talk key row heard. Rune hears a release only inside the open modal's scope, so
//! each modal hears these keys too ([`hears_call_keys`]): a key held as a dialog opens is still
//! let go.

use papo_sdk::InputMode;
use rune::{El, Key, KeyEvent, PhysicalInput, Tx};

use super::Shell;
use crate::call::Event;
use crate::call_keys::{Down, Listening, Up};
use crate::push_to_talk_key::PushToTalkKey;
use crate::settings::RowId;

/// Adds the call's keys to a window root or a modal's root: Rune offers a key to the root only
/// while no modal holds the keyboard, and a modal's keys stay in it.
pub(crate) fn hears_call_keys(scope: El) -> El {
    scope
        .on_key_preview(|shell: &mut Shell, key: &KeyEvent, tx: &mut Tx| {
            shell.call_key_down(key, tx)
        })
        .on_key_up(|shell: &mut Shell, key: &KeyEvent, tx: &mut Tx| shell.call_key_up(key, tx))
}

/// Every modal hears the call's keys (`.modal(…).hearing_call_keys()`) and every text input
/// observes physical key releases before Rune's IME release suppression (`eat_ime_key_up`) can
/// swallow a held push-to-talk key (`.hearing_call_physical_releases()`).
pub(crate) trait HearsCallKeys {
    /// This modal hears the call's keys while it holds the keyboard.
    fn hearing_call_keys(self) -> El;
    /// This text input observes physical releases of a held push-to-talk key before IME eating.
    fn hearing_call_physical_releases(self) -> El;
}

impl HearsCallKeys for El {
    fn hearing_call_keys(self) -> El {
        hears_call_keys(self)
    }

    fn hearing_call_physical_releases(self) -> El {
        self.on_physical_input(|shell: &mut Shell, event: &PhysicalInput, _tx: &mut Tx| {
            shell.call_physical_key_up(event)
        })
    }
}

impl Shell {
    /// Whether a press of Papo's own push-to-talk key pushes to talk now: in a call, in push to
    /// talk, and the desktop binding no push to talk of its own.
    fn push_to_talk_armed(&self) -> bool {
        self.call.active().is_some()
            && self.voice_settings().input.input.mode == InputMode::PushToTalk
            // Where the desktop binds push to talk, its shortcut is the one path.
            && !self.push_to_talk_anywhere()
    }

    /// A key went down; returns whether the call's keys took it.
    pub(crate) fn call_key_down(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let armed = self.push_to_talk_armed();
        let bound = self.voice_settings().input.key.clone();
        let down = self
            .call_keys
            .down(key, tx.physical_key(), bound.as_ref(), armed);
        match down {
            Down::Passed => false,
            Down::Taken(input) => {
                if let Some(input) = input {
                    self.call_press(Event::PushToTalk(input));
                }
                true
            }
            Down::Bound(bound) => {
                self.bind_push_to_talk_key(bound, tx);
                true
            }
        }
    }

    /// A key came up; returns whether the call's keys took it.
    pub(crate) fn call_key_up(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let bound = self.voice_settings().input.key.clone();
        match self.call_keys.up(key, tx.physical_key(), bound.as_ref()) {
            Up::Passed => false,
            Up::Taken => true,
            Up::Released(input) => {
                self.call_press(Event::PushToTalk(input));
                true
            }
            Up::Bound(bound) => {
                self.bind_push_to_talk_key(Some(bound), tx);
                true
            }
        }
    }

    /// Physical release observed on a focused text input before Rune's `eat_ime_key_up` runs.
    /// Consumes only a currently held non-modifier push-to-talk key so IME composition and normal
    /// typing are unaffected.
    pub(crate) fn call_physical_key_up(&mut self, event: &PhysicalInput) -> bool {
        let PhysicalInput::Key {
            key,
            pressed: false,
            ..
        } = event
        else {
            return false;
        };
        let bound = self.voice_settings().input.key.clone();
        if let Some(input) = self.call_keys.up_physical(*key, bound.as_ref()) {
            self.call_press(Event::PushToTalk(input));
            return true;
        }
        false
    }

    /// The window's own key handler hears a modifier key alone: its press or release.
    pub(super) fn call_modifier_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        match key.key {
            Key::Modifier { pressed: true, .. } => self.call_key_down(key, tx),
            Key::Modifier { pressed: false, .. } => self.call_key_up(key, tx),
            _ => false,
        }
    }

    /// The window lost the keyboard: a held key's release won't come here, and the row stops
    /// listening.
    pub(crate) fn call_keys_lost(&mut self) {
        self.call_keys.stop_listening();
        if let Some(input) = self.call_keys.lost() {
            self.call_press(Event::PushToTalk(input));
        }
    }

    /// The push-to-talk key or the input mode changed: a held key is lost, and the next press is
    /// a new hold.
    pub(super) fn call_keys_rebound(&mut self) {
        if let Some(input) = self.call_keys.rebound() {
            self.call_press(Event::PushToTalk(input));
        }
    }

    /// The Push to talk key row was pressed: it listens for a key, or stops listening.
    pub(crate) fn push_to_talk_key_row_pressed(&mut self) {
        if self.call_keys.listening() != Listening::Off {
            self.call_keys.stop_listening();
            return;
        }
        if let Some(input) = self.call_keys.listen() {
            self.call_press(Event::PushToTalk(input));
        }
    }

    /// The row stops listening: its page went, or the panel closed.
    pub(super) fn push_to_talk_key_row_left(&mut self) {
        self.call_keys.stop_listening();
    }

    /// What the Push to talk key row shows: whether it listens.
    pub(crate) fn push_to_talk_listening(&self) -> Listening {
        self.call_keys.listening()
    }

    /// The row heard `bound` (or Backspace: no key): it is saved, and a key held before is
    /// lost.
    fn bind_push_to_talk_key(&mut self, bound: Option<PushToTalkKey>, tx: &mut Tx) {
        let mut next = self.voice_settings().clone();
        if next.input.key == bound {
            return;
        }
        next.input.key = bound;
        self.call_keys_rebound();
        self.set_voice(next, Some(RowId::PushToTalkKey), tx);
    }
}

#[cfg(test)]
mod tests {
    /// How far after a modal's call its `.hearing_call_keys()` may come.
    const NEAR_BYTES: usize = 240;

    /// Each modal in the crate's sources (`.modal(`, `.modal_tx(`, `.modal_trap(`) is followed
    /// closely by `.hearing_call_keys()`, so no dialog, menu or viewer keeps a push-to-talk
    /// key's release from the call.
    #[test]
    fn every_modal_hears_the_call_s_keys() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = Vec::new();
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().is_none_or(|ext| ext != "rs") || path.ends_with("call_keys.rs")
                {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap();
                let modals = [".modal(", ".modal_tx(", ".modal_trap("]
                    .iter()
                    .flat_map(|modal| source.match_indices(modal))
                    .map(|(at, _)| at);
                for at in modals {
                    // Within the modal's own call and the lines after it (a dismiss closure
                    // may hold statements of its own).
                    let rest = &source[at..];
                    let near = &rest[..rest.floor_char_boundary(NEAR_BYTES)];
                    if !near.contains(".hearing_call_keys()") {
                        missing.push(format!("{}:{at}", path.display()));
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "modals that don't hear the call's keys: {missing:?}"
        );
    }

    /// Each `text_input(` in the crate attaches `.hearing_call_physical_releases()`, so IME
    /// composition in any field never eats a held push-to-talk key's release.
    #[test]
    fn every_text_input_hears_call_physical_releases() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = Vec::new();
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().is_none_or(|ext| ext != "rs") || path.ends_with("call_keys.rs")
                {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap();
                for (at, _) in source.match_indices("text_input(") {
                    let rest = &source[at..];
                    let near = &rest[..rest.floor_char_boundary(2048)];
                    if !near.contains(".hearing_call_physical_releases()") {
                        missing.push(format!("{}:{at}", path.display()));
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "text_inputs that don't hear physical call-key releases: {missing:?}"
        );
    }
}
