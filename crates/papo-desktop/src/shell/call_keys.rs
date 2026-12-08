//! The shell's side of the call's keys (`call_keys`): what feeds them, when push to talk is
//! armed, and binding the key the Push to talk key row heard.
//!
//! The keys reach the shell from the window: Rune's window-wide capture hears every press
//! before anything with focus, inside a modal or not, and every release that is not an input
//! method's ([`hear_call_keys`]). A modifier key alone reaches only the window's own `on_key`
//! (`App::modifier_keys`). A key pressed while an input method composes skips the capture and
//! goes to the field, whose editor takes the keys it edits with (Home, End, Backspace, with
//! Alt or Super too), so every text field hears the call's keys first itself ([`text_field`]),
//! inside any modal. Losing the keyboard lets a held key go.

use papo_sdk::InputMode;
use rune::{App, El, Key, KeyEvent, TextEdit, TextStyle, Tx};

use super::Shell;
use crate::call::Event;
use crate::call_keys::{Down, Listening, Up};
use crate::push_to_talk_key::PushToTalkKey;
use crate::settings::RowId;

/// The window's call keys: presses and releases from Rune's window-wide capture, and modifier
/// keys alone for the window's `on_key`, which can be the push-to-talk key. A press also ends a
/// control's tooltip (`tooltip`).
pub(crate) fn hear_call_keys(app: App<Shell>) -> App<Shell> {
    app.on_key_capture(|shell: &mut Shell, key: &KeyEvent, tx: &mut Tx| {
        // Any key going down ends a control's tooltip, as Rune's own.
        crate::tooltip::TooltipHost::tooltip_dismissed(shell, tx);
        shell.call_key_down(key, tx)
    })
    .on_key_up_capture(Shell::call_key_up)
    .modifier_keys()
}

/// A text field, as Rune's `text_input` draws it, that hears the call's keys before its
/// editor: Rune keeps a key pressed mid-composition from the window's capture, so without this
/// a push-to-talk chord on a key the field edits with (Alt+Home) would move its caret instead.
/// Outside a composition the capture took the key already, and one it passed passes here too.
/// Every text field is made here (`clippy.toml` refuses Rune's own).
pub(crate) fn text_field(edit: &TextEdit, style: TextStyle) -> El {
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place a text field is made, with the call's keys"
    )]
    let field = rune::text_input(edit, style);
    field.on_key_preview(|shell: &mut Shell, key: &KeyEvent, tx: &mut Tx| {
        shell.call_key_down(key, tx)
    })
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
