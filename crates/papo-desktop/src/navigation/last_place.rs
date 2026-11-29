//! What the last place (`shell::last_place`) asks of the navigation:
//! whether a place was chosen yet, and each server's channel picked, set or
//! read without navigating. The rest of the navigation is the parent's.

use papo_sdk::ServerId;

use super::Navigation;

impl Navigation {
    /// Whether a place was chosen since launch, not only fallen back to.
    pub(crate) fn chosen(&self) -> bool {
        self.chosen
    }

    /// `channel` is `server`'s from the last launch: it shows there unless
    /// one was picked already. A channel the server no longer has falls back
    /// as any pick does (`selected_channel`).
    pub(crate) fn restore_channel(&mut self, server: ServerId, channel: String) {
        self.channels.entry(server).or_insert(channel);
    }

    /// The server shows another account now: its channel becomes that
    /// account's last (`channel`), or none, which falls back to the first.
    /// The one picked was the other account's.
    pub(crate) fn account_switched(&mut self, server: ServerId, channel: Option<String>) {
        match channel {
            Some(channel) => {
                self.channels.insert(server, channel);
            }
            None => {
                self.channels.remove(&server);
            }
        }
    }

    /// The channel picked on `server`, without falling back to its first.
    pub(crate) fn picked_channel(&self, server: ServerId) -> Option<&str> {
        self.channels.get(&server).map(String::as_str)
    }
}
