//! The push-to-talk key while Papo has the focus (`docs/design.md` §17.9, §17.10), and Voice
//! and video's Push to talk key row listening for one. The one place key presses and releases
//! become push to talk: the stage, the pill, the viewer and the tray only show what the SDK
//! says (`mic_transmission`), and Ctrl+⇧M and Ctrl+⇧H are the window's keys (`shell/app_keys`).
//!
//! The key holds push to talk as a source of its own (`PushToTalkSource`), a new number each
//! time the key is bound or the mode changes, so a key bound anew never inherits a hold, and
//! a release the SDK gets for an older one holds nothing. A press counts only while the call is
//! in push to talk; a repeat while held sends nothing more. A held key is let go when it comes
//! up (including via physical-release observation on focused text inputs while an IME composes),
//! and lost (cancelling any pending release delay too) when the window loses the keyboard,
//! hides, the key or mode changes, a global push-to-talk key takes over, or the row starts
//! listening. (Each modal hears the keys too, `shell/call_keys.rs`.)
//!
//! While the row listens, every key goes to it: nothing it takes ever pushes to talk or works a
//! call. Escape stops listening, Backspace leaves no key, a key that types, is one of Papo's
//! own, or has no stable name is refused (`push_to_talk_key`), any other is bound. A single
//! modifier going down waits: it is bound alone when it comes up with no other modifier or key
//! pressed meanwhile; holding a second modifier turns it into a chord until a key finishes it
//! or all modifiers come up. Pure: the shell feeds it (`shell/call_keys.rs`).

use papo_sdk::PushToTalkSource;
use rune::{Key, KeyEvent, Modifier, PhysicalKeyCode};

use crate::call::PushToTalkInput;
use crate::push_to_talk_key::{PushToTalkKey, Refused};

/// Whether the Push to talk key row waits for a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Listening {
    /// Not listening.
    #[default]
    Off,
    /// Waiting for a key.
    Waiting,
    /// Waiting again, after a refused key.
    Refused(Refused),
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

/// What a key coming up came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Up {
    /// Not a call key's.
    Passed,
    /// The held key let go.
    Released(PushToTalkInput),
    /// The listening row heard a modifier come up with no key pressed meanwhile: it is the key.
    Bound(PushToTalkKey),
    /// The listening row's, binding nothing.
    Taken,
}

/// Whether this source has an active hold or a release whose SDK release delay may still run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Hold {
    /// No hold and no uncancelled release on this source.
    #[default]
    Idle,
    /// The key is physically down and `Pressed` was sent.
    Held,
    /// The key came up (`Released` was sent); the SDK's release delay may still be running.
    Releasing,
}

/// Modifier keys held while the Push to talk key row is listening.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum ListeningModifiers {
    /// No modifier held.
    #[default]
    None,
    /// One modifier held alone: releasing it with no other key binds it.
    One(Modifier),
    /// Multiple modifiers held (or a chord started): releasing one must not bind it alone.
    Multiple(Vec<Modifier>),
}

/// The focused push-to-talk key's state.
#[derive(Debug, Default)]
pub(crate) struct CallKeys {
    /// The number the focused key holds push to talk as now.
    source: u64,
    hold: Hold,
    listening: Listening,
    /// Modifiers held while listening.
    listening_modifiers: ListeningModifiers,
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
        if self.hold == Hold::Held {
            return Down::Taken(None);
        }
        self.hold = Hold::Held;
        Down::Taken(Some(PushToTalkInput::Pressed(self.source())))
    }

    /// `key` came up: the held key, if it is it; while listening, a lone modifier's release.
    pub(crate) fn up(
        &mut self,
        key: &KeyEvent,
        physical: Option<PhysicalKeyCode>,
        bound: Option<&PushToTalkKey>,
    ) -> Up {
        if self.listening != Listening::Off {
            return self.listening_up(key);
        }
        if self.hold != Hold::Held || !bound.is_some_and(|bound| bound.released_by(key, physical)) {
            return Up::Passed;
        }
        self.hold = Hold::Releasing;
        Up::Released(PushToTalkInput::Released(self.source()))
    }

    /// Physical key release observed directly on a focused text input before Rune's IME release
    /// suppression runs. Handles only a currently held non-modifier push-to-talk key so typing
    /// and IME composition are unaffected.
    pub(crate) fn up_physical(
        &mut self,
        physical: PhysicalKeyCode,
        bound: Option<&PushToTalkKey>,
    ) -> Option<PushToTalkInput> {
        if self.listening != Listening::Off || self.hold != Hold::Held {
            return None;
        }
        if bound.and_then(PushToTalkKey::physical_key) != Some(physical) {
            return None;
        }
        self.hold = Hold::Releasing;
        Some(PushToTalkInput::Released(self.source()))
    }

    /// The window lost the keyboard or hid: a held key or pending release delay ends now.
    pub(crate) fn lost(&mut self) -> Option<PushToTalkInput> {
        if self.hold == Hold::Idle {
            return None;
        }
        self.hold = Hold::Idle;
        Some(PushToTalkInput::Lost(self.source()))
    }

    /// The key, mode, or active path changed: any hold or pending release delay is lost, and the
    /// next press is a new source.
    pub(crate) fn rebound(&mut self) -> Option<PushToTalkInput> {
        let lost = self.lost();
        self.source += 1;
        lost
    }

    /// The active call ended or switched to a new attempt: drop local hold tracking without
    /// cancelling the new attempt.
    pub(crate) fn call_changed(&mut self) {
        self.hold = Hold::Idle;
    }

    /// The row starts listening; any hold or pending release delay is lost.
    pub(crate) fn listen(&mut self) -> Option<PushToTalkInput> {
        self.listening = Listening::Waiting;
        self.listening_modifiers = ListeningModifiers::None;
        self.lost()
    }

    /// The row stops listening (it went, its page or the window lost the keyboard).
    pub(crate) fn stop_listening(&mut self) {
        self.listening = Listening::Off;
        self.listening_modifiers = ListeningModifiers::None;
    }

    fn source(&self) -> PushToTalkSource {
        PushToTalkSource::from_raw(self.source)
    }

    fn listening_up(&mut self, key: &KeyEvent) -> Up {
        let Key::Modifier {
            modifier,
            pressed: false,
        } = key.key
        else {
            return Up::Taken;
        };
        match std::mem::take(&mut self.listening_modifiers) {
            ListeningModifiers::One(waiting) if waiting == modifier => {
                match PushToTalkKey::modifier(waiting) {
                    Ok(bound) => {
                        self.listening = Listening::Off;
                        Up::Bound(bound)
                    }
                    Err(refused) => {
                        self.listening = Listening::Refused(refused);
                        Up::Taken
                    }
                }
            }
            ListeningModifiers::One(waiting) => {
                self.listening_modifiers = ListeningModifiers::One(waiting);
                Up::Taken
            }
            ListeningModifiers::Multiple(mut held) => {
                held.retain(|each| *each != modifier);
                if !held.is_empty() {
                    self.listening_modifiers = ListeningModifiers::Multiple(held);
                }
                Up::Taken
            }
            ListeningModifiers::None => Up::Taken,
        }
    }

    fn offered(&mut self, key: &KeyEvent, physical: Option<PhysicalKeyCode>) -> Down {
        match key.key {
            // One modifier alone waits to bind on release; a second modifier turns it into a
            // chord so releasing one never binds a lone modifier by accident.
            Key::Modifier {
                modifier,
                pressed: true,
            } => {
                self.listening_modifiers = match std::mem::take(&mut self.listening_modifiers) {
                    ListeningModifiers::None => ListeningModifiers::One(modifier),
                    ListeningModifiers::One(first) if first == modifier => {
                        ListeningModifiers::One(first)
                    }
                    ListeningModifiers::One(first) => {
                        ListeningModifiers::Multiple(vec![first, modifier])
                    }
                    ListeningModifiers::Multiple(mut held) => {
                        if !held.contains(&modifier) {
                            held.push(modifier);
                        }
                        ListeningModifiers::Multiple(held)
                    }
                };
                return Down::Taken(None);
            }
            Key::Modifier { pressed: false, .. } => return Down::Taken(None),
            Key::Escape => {
                self.stop_listening();
                return Down::Taken(None);
            }
            Key::Backspace => {
                self.stop_listening();
                return Down::Bound(None);
            }
            _ => {}
        }
        self.listening_modifiers = ListeningModifiers::None;
        match PushToTalkKey::offered(key, physical) {
            Ok(bound) => {
                self.listening = Listening::Off;
                Down::Bound(Some(bound))
            }
            Err(refused) => {
                self.listening = Listening::Refused(refused);
                Down::Taken(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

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
            Up::Released(PushToTalkInput::Released(PushToTalkSource::from_raw(0)))
        );
        assert_eq!(
            keys.up(&key, physical, Some(&bound)),
            Up::Passed,
            "a duplicate"
        );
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
        assert_eq!(keys.up(&key, physical, Some(&bound())), Up::Passed);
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
            Up::Passed,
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
        assert_eq!(keys.listening(), Listening::Refused(Refused::Types));
        // The bound key itself, pressed while listening, binds rather than pushes to talk.
        assert_eq!(
            keys.down(&key, physical, Some(&bound), true),
            Down::Bound(Some(bound.clone()))
        );
        assert_eq!(keys.listening(), Listening::Off);

        // A modifier alone is bound as it comes up with nothing pressed meanwhile.
        keys.listen();
        let right_alt = |pressed| KeyEvent {
            key: Key::Modifier {
                modifier: Modifier::AltRight,
                pressed,
            },
            mods: Mods::default(),
        };
        assert_eq!(
            keys.down(&right_alt(true), None, Some(&bound), true),
            Down::Taken(None)
        );
        assert_eq!(
            keys.up(&right_alt(false), None, Some(&bound)),
            Up::Bound(PushToTalkKey::Modifier(Modifier::AltRight))
        );
        assert_eq!(keys.listening(), Listening::Off);

        // With a key pressed while it is down, the chord is the key.
        keys.listen();
        keys.down(&right_alt(true), None, Some(&bound), true);
        let alt = Mods {
            alt: true,
            ..Mods::default()
        };
        let chord = KeyEvent {
            key: Key::Function(5),
            mods: alt,
        };
        let Down::Bound(Some(bound)) = keys.down(&chord, Some(PhysicalKeyCode::F5), None, true)
        else {
            panic!("the chord binds");
        };
        assert_eq!(bound.label(), "Alt+F5");
        assert_eq!(keys.up(&right_alt(false), None, None), Up::Passed);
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

    #[test]
    fn forced_cancellation_during_release_delay_still_sends_lost() {
        let mut keys = CallKeys::default();
        let (key, physical) = f9();
        let bound = bound();
        assert_eq!(keys.down(&key, physical, Some(&bound), true), pressed(0));
        assert_eq!(
            keys.up(&key, physical, Some(&bound)),
            Up::Released(PushToTalkInput::Released(PushToTalkSource::from_raw(0)))
        );
        // Key is already up, but SDK's release delay may still be open: lost() must cancel it.
        assert_eq!(
            keys.lost(),
            Some(PushToTalkInput::Lost(PushToTalkSource::from_raw(0)))
        );
        assert_eq!(keys.lost(), None, "already cancelled");

        // Same for rebound() and listen() during release delay.
        assert_eq!(keys.down(&key, physical, Some(&bound), true), pressed(0));
        assert_eq!(
            keys.up(&key, physical, Some(&bound)),
            Up::Released(PushToTalkInput::Released(PushToTalkSource::from_raw(0)))
        );
        assert_eq!(
            keys.rebound(),
            Some(PushToTalkInput::Lost(PushToTalkSource::from_raw(0)))
        );
        assert_eq!(keys.down(&key, physical, Some(&bound), true), pressed(1));
        assert_eq!(
            keys.up(&key, physical, Some(&bound)),
            Up::Released(PushToTalkInput::Released(PushToTalkSource::from_raw(1)))
        );
        assert_eq!(
            keys.listen(),
            Some(PushToTalkInput::Lost(PushToTalkSource::from_raw(1)))
        );
    }

    #[test]
    fn holding_two_modifiers_while_listening_does_not_bind_either_alone() {
        let mut keys = CallKeys::default();
        let modifier = |m, pressed| KeyEvent {
            key: Key::Modifier {
                modifier: m,
                pressed,
            },
            mods: Mods::default(),
        };
        keys.listen();
        assert_eq!(
            keys.down(&modifier(Modifier::ControlLeft, true), None, None, true),
            Down::Taken(None)
        );
        assert_eq!(
            keys.down(&modifier(Modifier::AltLeft, true), None, None, true),
            Down::Taken(None)
        );
        // Releasing the second modifier must not bind AltLeft alone.
        assert_eq!(
            keys.up(&modifier(Modifier::AltLeft, false), None, None),
            Up::Taken
        );
        assert_eq!(keys.listening(), Listening::Waiting);
        assert_eq!(
            keys.up(&modifier(Modifier::ControlLeft, false), None, None),
            Up::Taken
        );
        assert_eq!(keys.listening(), Listening::Waiting);
        // Pressing a single modifier afterwards binds normally on release.
        keys.down(&modifier(Modifier::AltRight, true), None, None, true);
        assert_eq!(
            keys.up(&modifier(Modifier::AltRight, false), None, None),
            Up::Bound(PushToTalkKey::Modifier(Modifier::AltRight))
        );
    }

    #[test]
    fn refused_keys_preserve_their_reason() {
        let mut keys = CallKeys::default();
        keys.listen();
        let pause = KeyEvent {
            key: Key::Pause,
            mods: Mods::default(),
        };
        assert_eq!(
            keys.down(&pause, Some(PhysicalKeyCode::Pause), None, true),
            Down::Taken(None)
        );
        assert_eq!(keys.listening(), Listening::Refused(Refused::Unnamed));

        let f1 = KeyEvent {
            key: Key::Function(1),
            mods: Mods::default(),
        };
        assert_eq!(
            keys.down(&f1, Some(PhysicalKeyCode::F1), None, true),
            Down::Taken(None)
        );
        assert_eq!(keys.listening(), Listening::Refused(Refused::Papos));
    }
}
