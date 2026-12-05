//! Papo's three shortcuts at the portal, with their ids, and the keys the desktop has for each
//! as it describes them. The portal's requests and signals are `global_shortcuts`'.

use std::collections::HashMap;

use zbus::zvariant::OwnedVariant;

/// Shortcuts as the portal lists them: each id with its properties.
pub(super) type Listed = Vec<(String, HashMap<String, OwnedVariant>)>;

/// One of Papo's shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Shortcut {
    /// Push to talk: held to send.
    PushToTalk,
    /// Turns the microphone on or off.
    Microphone,
    /// Turns the sound on or off.
    Sound,
}

impl Shortcut {
    /// All three, as they are bound.
    pub(crate) const ALL: [Shortcut; 3] =
        [Shortcut::PushToTalk, Shortcut::Microphone, Shortcut::Sound];

    /// Its id at the portal: kept across releases, so the desktop keeps the person's keys.
    pub(super) fn id(self) -> &'static str {
        match self {
            Shortcut::PushToTalk => "push-to-talk",
            Shortcut::Microphone => "toggle-microphone",
            Shortcut::Sound => "toggle-sound",
        }
    }

    pub(super) fn of_id(id: &str) -> Option<Shortcut> {
        Shortcut::ALL
            .into_iter()
            .find(|shortcut| shortcut.id() == id)
    }
}

/// The keys the desktop has for each shortcut, as it describes them ("Meta+Space"); none for
/// one the person hasn't set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Triggers(HashMap<Shortcut, String>);

impl Triggers {
    /// The key set for `shortcut`, as the desktop describes it.
    pub(crate) fn of(&self, shortcut: Shortcut) -> Option<&str> {
        self.0.get(&shortcut).map(String::as_str)
    }

    /// The same keys with `shortcut` set to `key`.
    #[cfg(test)]
    pub(crate) fn with(mut self, shortcut: Shortcut, key: &str) -> Triggers {
        self.0.insert(shortcut, key.to_owned());
        self
    }

    /// From the portal's list of shortcuts and their properties.
    pub(super) fn read(shortcuts: &Listed) -> Triggers {
        Triggers(
            shortcuts
                .iter()
                .filter_map(|(id, properties)| {
                    let shortcut = Shortcut::of_id(id)?;
                    let trigger = properties
                        .get("trigger_description")
                        .and_then(|value| String::try_from(value.clone()).ok())
                        .filter(|trigger| !trigger.trim().is_empty())?;
                    Some((shortcut, trigger))
                })
                .collect(),
        )
    }
}
