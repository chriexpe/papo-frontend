//! The push-to-talk key Papo hears while it has the focus (`docs/design.md` §17.9, Push to talk
//! key, where the desktop offers no shortcuts for other apps): a key, by where it sits on the
//! keyboard, and whether a press or release is it.
//!
//! A key that types is refused: a letter, digit, space or punctuation alone would be taken from
//! every text field while it pushes to talk (Rune's rule for keys taken from typing,
//! `Shortcut::require_modifier`). So is one of Papo's own or the editor's: a chord with Ctrl alone
//! held (copy, undo, Ctrl+⇧M), F1, F6, F11, Alt with an arrow. What is left is a function key,
//! Print Screen, a modifier key alone (Right Ctrl, say), or a key with Alt or Super held. Shift
//! is ignored while it is held, and any other modifier held with a key alone too: talking while
//! holding Shift for a capital works.
//!
//! Owns the key and its saved form (Rune's layout-independent name, `modifier:` and a side for
//! a modifier alone); holding it is `call_keys`'s.

use rune::{Key, KeyEvent, Modifier, Mods, PhysicalKeyCode, Shortcut};

/// What a modifier alone is saved as, before its name.
const MODIFIER_PREFIX: &str = "modifier:";

/// The modifiers a key alone can be: by side.
const MODIFIERS: [(Modifier, &str); 9] = [
    (Modifier::ShiftLeft, "shift_left"),
    (Modifier::ShiftRight, "shift_right"),
    (Modifier::ControlLeft, "control_left"),
    (Modifier::ControlRight, "control_right"),
    (Modifier::AltLeft, "alt_left"),
    (Modifier::AltRight, "alt_right"),
    (Modifier::SuperLeft, "super_left"),
    (Modifier::SuperRight, "super_right"),
    (Modifier::Fn, "fn"),
];

/// The key that pushes to talk while Papo has the focus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PushToTalkKey {
    /// A key that doesn't type, or one with Ctrl, Alt or Super.
    Key(Shortcut),
    /// A modifier key alone.
    Modifier(Modifier),
}

/// Why a key offered as the push-to-talk key wasn't taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// It types: it would be taken from every text field.
    Types,
    /// It is one of Papo's own keys, or the editor's.
    Papos,
    /// Rune has no stable name for it, so it couldn't be kept.
    Unnamed,
}

impl PushToTalkKey {
    /// A non-modifier key or chord offered while the row listens: its physical key and modifiers.
    pub(crate) fn offered(
        key: &KeyEvent,
        physical: Option<PhysicalKeyCode>,
    ) -> Result<PushToTalkKey, Refused> {
        let physical = physical.ok_or(Refused::Unnamed)?;
        let shortcut =
            Shortcut::from_physical_key(physical, key.mods).map_err(|_| Refused::Unnamed)?;
        shortcut.require_modifier().map_err(|_| Refused::Types)?;
        if papos(&shortcut) {
            return Err(Refused::Papos);
        }
        Ok(PushToTalkKey::Key(shortcut))
    }

    /// A modifier key alone, if Papo knows a stable name to save and show it under.
    pub(crate) fn modifier(modifier: Modifier) -> Result<PushToTalkKey, Refused> {
        modifier_name(modifier)
            .map(|_| PushToTalkKey::Modifier(modifier))
            .ok_or(Refused::Unnamed)
    }

    /// The physical key code for a non-modifier key or chord; `None` for a lone modifier.
    pub(crate) fn physical_key(&self) -> Option<PhysicalKeyCode> {
        match self {
            PushToTalkKey::Key(shortcut) => Some(shortcut.physical_key()),
            PushToTalkKey::Modifier(_) => None,
        }
    }

    /// Whether `key` (with its physical key) is this key going down, or repeating.
    pub(crate) fn pressed_by(&self, key: &KeyEvent, physical: Option<PhysicalKeyCode>) -> bool {
        match (self, &key.key) {
            (PushToTalkKey::Modifier(own), Key::Modifier { modifier, pressed }) => {
                own == modifier && *pressed
            }
            (PushToTalkKey::Key(shortcut), _) => {
                physical == Some(shortcut.physical_key()) && holds(shortcut.modifiers(), key.mods)
            }
            _ => false,
        }
    }

    /// Whether `key` is this key coming up. A chord ends when its key does, whatever modifiers
    /// are still held.
    pub(crate) fn released_by(&self, key: &KeyEvent, physical: Option<PhysicalKeyCode>) -> bool {
        match (self, &key.key) {
            (PushToTalkKey::Modifier(own), Key::Modifier { modifier, pressed }) => {
                own == modifier && !*pressed
            }
            (PushToTalkKey::Key(shortcut), _) => physical == Some(shortcut.physical_key()),
            _ => false,
        }
    }

    /// How it is saved, or `None` if an unknown modifier has no stable saved form.
    pub(crate) fn saved(&self) -> Option<String> {
        match self {
            PushToTalkKey::Key(shortcut) => Some(shortcut.to_string()),
            PushToTalkKey::Modifier(modifier) => {
                modifier_name(*modifier).map(|name| format!("{MODIFIER_PREFIX}{name}"))
            }
        }
    }

    /// The key saved as `saved`, if it still reads as one Papo takes.
    pub(crate) fn of_saved(saved: &str) -> Option<PushToTalkKey> {
        if let Some(name) = saved.strip_prefix(MODIFIER_PREFIX) {
            return MODIFIERS
                .iter()
                .find(|(_, each)| *each == name)
                .map(|(modifier, _)| PushToTalkKey::Modifier(*modifier));
        }
        let shortcut: Shortcut = saved.parse().ok()?;
        shortcut.require_modifier().ok()?;
        (!papos(&shortcut)).then_some(PushToTalkKey::Key(shortcut))
    }

    /// The keycaps it shows as, joined with `+`: F9, Ctrl and the backquote key, Right Ctrl.
    pub(crate) fn label(&self) -> String {
        match self {
            PushToTalkKey::Key(shortcut) => shortcut.keycaps().join("+"),
            PushToTalkKey::Modifier(modifier) => crate::strings::modifier_key(*modifier).to_owned(),
        }
    }
}

/// The stable saved name of `modifier`, or `None` for any unknown modifier variant.
fn modifier_name(modifier: Modifier) -> Option<&'static str> {
    MODIFIERS
        .iter()
        .find(|(each, _)| *each == modifier)
        .map(|(_, name)| *name)
}

/// Whether `shortcut` is one of Papo's own keys or the editor's: a chord with Ctrl alone held
/// (Shift aside), F1 (the shortcuts sheet), F6 (the stage), F11 (full screen), Alt and an arrow
/// (channels, history).
fn papos(shortcut: &Shortcut) -> bool {
    use PhysicalKeyCode::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, F1, F6, F11};
    let mods = shortcut.modifiers();
    let key = shortcut.physical_key();
    let ctrl_alone = mods.ctrl && !mods.alt && !mods.logo;
    let bare = !mods.ctrl && !mods.alt && !mods.logo && !mods.shift;
    let alt_alone = mods.alt && !mods.ctrl && !mods.logo;
    ctrl_alone
        || (bare && matches!(key, F1 | F6 | F11))
        || (alt_alone && matches!(key, ArrowDown | ArrowLeft | ArrowRight | ArrowUp))
}

/// Whether `held` includes the chord's own Ctrl, Alt and Super, as they are; Shift is never
/// required or refused.
fn holds(chord: Mods, held: Mods) -> bool {
    chord.ctrl == held.ctrl && chord.alt == held.alt && chord.logo == held.logo
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    fn alt() -> Mods {
        Mods {
            alt: true,
            ..Mods::default()
        }
    }

    fn ctrl() -> Mods {
        Mods {
            ctrl: true,
            cmd: !cfg!(target_os = "macos"),
            ..Mods::default()
        }
    }

    #[test]
    fn keys_that_type_are_refused_and_others_taken() {
        let letter = press(Key::Text("a".into()), Mods::default());
        assert_eq!(
            PushToTalkKey::offered(&letter, Some(PhysicalKeyCode::KeyA)),
            Err(Refused::Types)
        );
        let space = press(Key::Text(" ".into()), Mods::default());
        assert_eq!(
            PushToTalkKey::offered(&space, Some(PhysicalKeyCode::Space)),
            Err(Refused::Types)
        );
        let f9 = press(Key::Function(9), Mods::default());
        assert!(PushToTalkKey::offered(&f9, Some(PhysicalKeyCode::F9)).is_ok());
        let chord = press(Key::Command('`'), ctrl());
        assert_eq!(
            PushToTalkKey::offered(&chord, Some(PhysicalKeyCode::Backquote)),
            Err(Refused::Papos),
            "Ctrl chords are Papo's and the editor's"
        );
        let super_chord = press(
            Key::Text("`".into()),
            Mods {
                logo: true,
                ..Mods::default()
            },
        );
        assert!(PushToTalkKey::offered(&super_chord, Some(PhysicalKeyCode::Backquote)).is_ok());
        let f1 = press(Key::Function(1), Mods::default());
        assert_eq!(
            PushToTalkKey::offered(&f1, Some(PhysicalKeyCode::F1)),
            Err(Refused::Papos)
        );
        assert_eq!(
            PushToTalkKey::modifier(Modifier::ControlRight),
            Ok(PushToTalkKey::Modifier(Modifier::ControlRight))
        );
        let pause = press(Key::Pause, Mods::default());
        assert_eq!(
            PushToTalkKey::offered(&pause, Some(PhysicalKeyCode::Pause)),
            Err(Refused::Unnamed)
        );
    }

    #[test]
    fn a_key_is_matched_where_it_sits_and_shift_never_matters() {
        let f9 = PushToTalkKey::offered(
            &press(Key::Function(9), Mods::default()),
            Some(PhysicalKeyCode::F9),
        )
        .unwrap();
        let shifted = Mods {
            shift: true,
            ..Mods::default()
        };
        assert!(f9.pressed_by(&press(Key::Function(9), shifted), Some(PhysicalKeyCode::F9)));
        assert!(!f9.pressed_by(&press(Key::Function(9), ctrl()), Some(PhysicalKeyCode::F9)));
        assert!(!f9.pressed_by(
            &press(Key::Function(8), Mods::default()),
            Some(PhysicalKeyCode::F8)
        ));
        // A chord ends when its key comes up, its modifiers held or not.
        let chord = PushToTalkKey::offered(
            &press(Key::Text("`".into()), alt()),
            Some(PhysicalKeyCode::Backquote),
        )
        .unwrap();
        let up = press(Key::Text("`".into()), Mods::default());
        assert!(!chord.pressed_by(&up, Some(PhysicalKeyCode::Backquote)));
        assert!(chord.released_by(&up, Some(PhysicalKeyCode::Backquote)));
    }

    #[test]
    fn a_modifier_alone_is_its_side_going_down_and_up() {
        let right = PushToTalkKey::Modifier(Modifier::ControlRight);
        let event = |modifier, pressed| press(Key::Modifier { modifier, pressed }, Mods::default());
        assert!(right.pressed_by(&event(Modifier::ControlRight, true), None));
        assert!(!right.pressed_by(&event(Modifier::ControlLeft, true), None));
        assert!(right.released_by(&event(Modifier::ControlRight, false), None));
        assert!(!right.released_by(&event(Modifier::ControlRight, true), None));
    }

    #[test]
    fn a_key_reads_back_as_it_was_saved_and_a_typing_key_never_does() {
        for key in [
            PushToTalkKey::Modifier(Modifier::AltRight),
            PushToTalkKey::offered(
                &press(Key::Function(13), Mods::default()),
                Some(PhysicalKeyCode::F13),
            )
            .unwrap(),
            PushToTalkKey::offered(
                &press(Key::Text("`".into()), alt()),
                Some(PhysicalKeyCode::Backquote),
            )
            .unwrap(),
        ] {
            let saved = key.saved().expect("known key has a saved form");
            assert_eq!(PushToTalkKey::of_saved(&saved), Some(key));
        }
        assert_eq!(PushToTalkKey::of_saved("a"), None);
        assert_eq!(PushToTalkKey::of_saved("ctrl+c"), None, "one of Papo's own");
        assert_eq!(PushToTalkKey::of_saved("modifier:nonsense"), None);
        assert_eq!(PushToTalkKey::of_saved(""), None);
    }
}
