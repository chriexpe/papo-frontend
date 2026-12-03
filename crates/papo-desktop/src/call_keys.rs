//! The push-to-talk key while Papo has the focus (`docs/design.md` §17.9, §17.10), and Voice
//! and video's Push to talk key row listening for one. The one place key presses and releases
//! become push to talk: the stage, the pill, the viewer and the tray only show what the SDK
//! says (`mic_transmission`), and Ctrl+⇧M and Ctrl+⇧H are the window's keys (`shell/app_keys`).
//!
//! The key holds push to talk as a source of its own (`PushToTalkSource`), a new number each
//! time the key is bound or the mode changes, so a key bound anew never inherits a hold, and
//! a release the SDK gets for an older one holds nothing. A press counts only while the call is
//! in push to talk; a repeat while held sends nothing more. A held key is let go when it comes
//! up, and lost (no release delay) when the window loses the keyboard, a modal takes it, the key
//! or mode changes, or the row starts listening: a release can't be counted on to come.
//!
//! While the row listens, every key goes to it: nothing it takes ever pushes to talk or works a
//! call. Escape stops listening, Backspace leaves no key, a key that types is refused
//! (`push_to_talk_key`), any other is bound. Pure: the shell feeds it (`shell/call_keys.rs`).

use papo_sdk::PushToTalkSource;
use rune::{Key, KeyEvent, PhysicalKeyCode};

use crate::call::PushToTalkInput;
use crate::push_to_talk_key::PushToTalkKey;

/// Whether the Push to talk key row waits for a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Listening {
    /// Not listening.
    #[default]
    Off,
    /// Waiting for a key.
    Waiting,
    /// Waiting again, after a key that types.
    Refused,
}

/// What a key going down came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Down {
    /// Not a call key: the key goes on to the rest of the window.
    Passed,
    /// Taken, with what it does to push to talk, if anything.
    Taken(Option<PushToTalkInput>),
    /// The listening row took it: the push-to-talk key is now this (`None`: no key).
    Bound(Option<PushToTalkKey>),
}

/// The focused push-to-talk key's state.
#[derive(Debug, Default)]
pub(crate) struct CallKeys {
    /// The number the focused key holds push to talk as now.
    source: u64,
    /// The key is down and its press was sent.
    held: bool,
    listening: Listening,
}

impl CallKeys {
    /// Whether the Push to talk key row waits for a key.
    pub(crate) fn listening(&self) -> Listening {
        self.listening
    }

    /// `key` went down (or repeats). `bound` is the push-to-talk key; `armed` says whether a
    /// press would push to talk now (in a call, in push to talk, Papo's key the one that does).
    pub(crate) fn down(
        &mut self,
        key: &KeyEvent,
        physical: Option<PhysicalKeyCode>,
        bound: Option<&PushToTalkKey>,
        armed: bool,
    ) -> Down {
        if self.listening != Listening::Off {
            return self.offered(key, physical);
        }
        if !armed || !bound.is_some_and(|bound| bound.pressed_by(key, physical)) {
            return Down::Passed;
        }
        if self.held {
            return Down::Taken(None);
        }
        self.held = true;
        Down::Taken(Some(PushToTalkInput::Pressed(self.source())))
    }

    /// `key` came up: the held key, if it is it.
    pub(crate) fn up(
        &mut self,
        key: &KeyEvent,
        physical: Option<PhysicalKeyCode>,
        bound: Option<&PushToTalkKey>,
    ) -> Option<PushToTalkInput> {
        if !self.held || !bound.is_some_and(|bound| bound.released_by(key, physical)) {
            return None;
        }
        self.held = false;
        Some(PushToTalkInput::Released(self.source()))
    }

    /// The window lost the keyboard, or a modal took it: a held key's release may never come.
    pub(crate) fn lost(&mut self) -> Option<PushToTalkInput> {
        std::mem::take(&mut self.held).then(|| PushToTalkInput::Lost(self.source()))
    }

    /// The key or the mode changed: a held key is lost, and the next press is a new source.
    pub(crate) fn rebound(&mut self) -> Option<PushToTalkInput> {
        let lost = self.lost();
        self.source += 1;
        lost
    }

    /// The row starts listening; a held key is lost.
    pub(crate) fn listen(&mut self) -> Option<PushToTalkInput> {
        self.listening = Listening::Waiting;
        self.lost()
    }

    /// The row stops listening (it closed, or another page opened).
    pub(crate) fn stop_listening(&mut self) {
        self.listening = Listening::Off;
    }

    fn source(&self) -> PushToTalkSource {
        PushToTalkSource::from_raw(self.source)
    }

    fn offered(&mut self, key: &KeyEvent, physical: Option<PhysicalKeyCode>) -> Down {
        match key.key {
            // A modifier's release, or Shift on its way to a chord, binds nothing yet.
            Key::Modifier { pressed: false, .. } => return Down::Taken(None),
            Key::Escape => {
                self.listening = Listening::Off;
                return Down::Taken(None);
            }
            Key::Backspace => {
                self.listening = Listening::Off;
                return Down::Bound(None);
            }
            _ => {}
        }
        if let Ok(bound) = PushToTalkKey::offered(key, physical) {
            self.listening = Listening::Off;
            Down::Bound(Some(bound))
        } else {
            self.listening = Listening::Refused;
            Down::Taken(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Modifier, Mods};

    fn f9() -> (KeyEvent, Option<PhysicalKeyCode>) {
        (
            KeyEvent {
                key: Key::Function(9),
                mods: Mods::default(),
            },
            Some(PhysicalKeyCode::F9),
        )
    }

    fn bound() -> PushToTalkKey {
        let (key, physical) = f9();
        PushToTalkKey::offered(&key, physical).unwrap()
    }

    fn pressed(source: u64) -> Down {
        Down::Taken(Some(PushToTalkInput::Pressed(PushToTalkSource::from_raw(
            source,
        ))))
    }

    #[test]
    fn the_key_holds_while_down_and_repeats_send_nothing_more() {
        let mut keys = CallKeys::default();
        let (key, physical) = f9();
        let bound = bound();
        assert_eq!(keys.down(&key, physical, Some(&bound), true), pressed(0));
        assert_eq!(
            keys.down(&key, physical, Some(&bound), true),
            Down::Taken(None)
        );
        assert_eq!(
            keys.up(&key, physical, Some(&bound)),
            Some(PushToTalkInput::Released(PushToTalkSource::from_raw(0)))
        );
        assert_eq!(keys.up(&key, physical, Some(&bound)), None, "a duplicate");
    }

    #[test]
    fn outside_push_to_talk_or_without_a_key_the_key_passes() {
        let mut keys = CallKeys::default();
        let (key, physical) = f9();
        assert_eq!(
            keys.down(&key, physical, Some(&bound()), false),
            Down::Passed
        );
        assert_eq!(keys.down(&key, physical, None, true), Down::Passed);
        assert_eq!(keys.up(&key, physical, Some(&bound())), None);
    }

    #[test]
    fn a_lost_or_rebound_key_ends_its_hold_and_the_next_press_is_a_new_source() {
        let mut keys = CallKeys::default();
        let (key, physical) = f9();
        let bound = bound();
        keys.down(&key, physical, Some(&bound), true);
        assert_eq!(
            keys.lost(),
            Some(PushToTalkInput::Lost(PushToTalkSource::from_raw(0)))
        );
        assert_eq!(keys.lost(), None);
        assert_eq!(
            keys.up(&key, physical, Some(&bound)),
            None,
            "its release is gone"
        );
        keys.down(&key, physical, Some(&bound), true);
        assert_eq!(
            keys.rebound(),
            Some(PushToTalkInput::Lost(PushToTalkSource::from_raw(0)))
        );
        assert_eq!(keys.down(&key, physical, Some(&bound), true), pressed(1));
    }

    #[test]
    fn listening_takes_every_key_and_binds_one_that_does_not_type() {
        let mut keys = CallKeys::default();
        let (key, physical) = f9();
        let bound = bound();
        keys.down(&key, physical, Some(&bound), true);
        assert!(
            keys.listen().is_some(),
            "a held key is lost as the row listens"
        );
        let letter = KeyEvent {
            key: Key::Text("a".into()),
            mods: Mods::default(),
        };
        assert_eq!(
            keys.down(&letter, Some(PhysicalKeyCode::KeyA), Some(&bound), true),
            Down::Taken(None)
        );
        assert_eq!(keys.listening(), Listening::Refused);
        // The bound key itself, pressed while listening, binds rather than pushes to talk.
        assert_eq!(
            keys.down(&key, physical, Some(&bound), true),
            Down::Bound(Some(bound.clone()))
        );
        assert_eq!(keys.listening(), Listening::Off);

        keys.listen();
        let right_alt = KeyEvent {
            key: Key::Modifier {
                modifier: Modifier::AltRight,
                pressed: true,
            },
            mods: Mods::default(),
        };
        assert_eq!(
            keys.down(&right_alt, None, Some(&bound), true),
            Down::Bound(Some(PushToTalkKey::Modifier(Modifier::AltRight)))
        );
    }

    #[test]
    fn escape_stops_listening_and_backspace_leaves_no_key() {
        let mut keys = CallKeys::default();
        let escape = KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        };
        keys.listen();
        assert_eq!(keys.down(&escape, None, None, true), Down::Taken(None));
        assert_eq!(keys.listening(), Listening::Off);
        keys.listen();
        let backspace = KeyEvent {
            key: Key::Backspace,
            mods: Mods::default(),
        };
        assert_eq!(keys.down(&backspace, None, None, true), Down::Bound(None));
    }
}
