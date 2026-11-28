//! The strings of Settings › Notifications (`docs/design.md` §8): its nav
//! row, the account's four switches, the line that says they follow the
//! account, and Channel notifications. The catalog entries are
//! `settings.notifications*` and the rows' keys.

use super::{I18N, Key, catalog};

/// The page's name.
pub(crate) fn settings_notifications() -> &'static str {
    text!("settings.notifications")
}

/// The nav row's line while Message notifications is on.
pub(crate) fn settings_notifications_on() -> &'static str {
    text!("settings.notifications_summary_on")
}

/// The nav row's line while Message notifications is off.
pub(crate) fn settings_notifications_off() -> &'static str {
    text!("settings.notifications_summary_off")
}

/// Message notifications, and its line.
pub(crate) fn settings_message_notifications() -> &'static str {
    text!("settings.message_notifications")
}

pub(crate) fn settings_message_notifications_sub() -> &'static str {
    text!("settings.message_notifications_sub")
}

/// Notify mentions.
pub(crate) fn settings_notify_mentions() -> &'static str {
    text!("settings.notify_mentions")
}

/// Show the message in the notification, and its line.
pub(crate) fn settings_show_message() -> &'static str {
    text!("settings.show_message")
}

pub(crate) fn settings_show_message_sub() -> &'static str {
    text!("settings.show_message_sub")
}

/// Sound.
pub(crate) fn settings_sound() -> &'static str {
    text!("settings.sound")
}

/// Channel notifications, and its line.
pub(crate) fn settings_channel_notifications() -> &'static str {
    text!("settings.channel_notifications")
}

pub(crate) fn settings_channel_notifications_sub() -> &'static str {
    text!("settings.channel_notifications_sub")
}

/// The line under the account's switches.
pub(crate) fn settings_follows_account(server: &str) -> String {
    template!("settings.follows_account", "server" => server)
}
