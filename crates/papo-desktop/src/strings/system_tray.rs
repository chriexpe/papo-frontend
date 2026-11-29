//! The strings of the system tray and of General › System (`docs/design.md`
//! §8, D9 additions): the tray's tooltip and menu, Close to tray and its
//! line without a tray, Start at login and Start in the tray, and the tray
//! counter's row. The catalog entries are
//! `tray.*` and the rows' keys.

use super::{I18N, Key, catalog};

/// The tray's tooltip while nothing is unread.
pub(crate) fn tray_tooltip() -> &'static str {
    text!("tray.tooltip")
}

/// The tray's tooltip with its count, as the badge writes it ("3", "99+").
pub(crate) fn tray_tooltip_count(count: &str) -> String {
    template!("tray.tooltip_count", "count" => count)
}

/// The tray's tooltip with a count of exactly one.
pub(crate) fn tray_tooltip_one() -> &'static str {
    text!("tray.tooltip_one")
}

/// The tray's tooltip while something is unread but nothing counts.
pub(crate) fn tray_tooltip_unread() -> &'static str {
    text!("tray.tooltip_unread")
}

/// The tray menu's first item while the window is hidden.
pub(crate) fn tray_open() -> &'static str {
    text!("tray.open")
}

/// The tray menu's first item while the window shows.
pub(crate) fn tray_hide() -> &'static str {
    text!("tray.hide")
}

/// General › System's group.
pub(crate) fn settings_group_system() -> &'static str {
    text!("settings.group_system")
}

/// Close to tray, and its lines with and without a tray.
pub(crate) fn settings_close_to_tray() -> &'static str {
    text!("settings.close_to_tray")
}

pub(crate) fn settings_close_to_tray_sub() -> &'static str {
    text!("settings.close_to_tray_sub")
}

pub(crate) fn settings_close_to_tray_none() -> &'static str {
    text!("settings.close_to_tray_none")
}

/// Start at login, and the line when it could not be changed.
pub(crate) fn settings_start_at_login() -> &'static str {
    text!("settings.start_at_login")
}

pub(crate) fn settings_start_at_login_failed() -> &'static str {
    text!("settings.start_at_login_failed")
}

/// Start at login's line while the system asks the person, and after they say no.
pub(crate) fn settings_start_at_login_waiting() -> &'static str {
    text!("settings.start_at_login_waiting")
}

pub(crate) fn settings_start_at_login_declined() -> &'static str {
    text!("settings.start_at_login_declined")
}

/// Start in the tray, and its line.
pub(crate) fn settings_start_in_tray() -> &'static str {
    text!("settings.start_in_tray")
}

pub(crate) fn settings_start_in_tray_sub() -> &'static str {
    text!("settings.start_in_tray_sub")
}

/// Notifications › Tray counter, and its line.
pub(crate) fn settings_tray_counter() -> &'static str {
    text!("settings.tray_counter")
}

pub(crate) fn settings_tray_counter_sub() -> &'static str {
    text!("settings.tray_counter_sub")
}

/// The Notifications nav line while notifications and the counter are on.
pub(crate) fn settings_notifications_summary_tray() -> &'static str {
    text!("settings.notifications_summary_tray")
}
