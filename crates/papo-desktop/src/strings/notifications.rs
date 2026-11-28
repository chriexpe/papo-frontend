//! The strings of a system notification (`docs/design.md` §8, D9 additions):
//! its title and the body it shows when the message is not. The catalog
//! entries are `notification.*`.

use super::{I18N, Key, catalog};

/// A channel message's title: "Lia · #general".
pub(crate) fn notification_title_channel(author: &str, channel: &str) -> String {
    template!("notification.title_channel", "author" => author, "channel" => channel)
}

/// A direct message's title: its author.
pub(crate) fn notification_title_direct(author: &str) -> String {
    template!("notification.title_direct", "author" => author)
}

/// A title with its server, when two or more servers are saved:
/// "Lia · #general (Lumen)".
pub(crate) fn notification_title_server(title: &str, server: &str) -> String {
    template!("notification.title_server", "title" => title, "server" => server)
}

/// The body of a channel message the notification does not show.
pub(crate) fn notification_new_message() -> &'static str {
    text!("notification.new_message")
}

/// The body of a direct message the notification does not show.
pub(crate) fn notification_direct_message() -> &'static str {
    text!("notification.direct_message")
}
