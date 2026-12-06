//! The rail's, the channel pane's and the server pill's strings, and the
//! badges'.

use super::{I18N, Key, PluralKey, catalog};

/// What assistive technology announces for the server rail.
pub(crate) fn rail_label() -> &'static str {
    text!("rail.label")
}

/// The sidebar (the rail and the channel or Direct pane) open over the conversation, and the
/// folded pill's hint: "Servers and channels".
pub(crate) fn sidebar_title() -> &'static str {
    text!("sidebar.title")
}

/// The folded sidebar's pill, for assistive technology: "Lumen, servers and channels".
pub(crate) fn sidebar_opener(name: &str) -> String {
    template!("sidebar.opener", "name" => name)
}

/// Ctrl+\, as the folded pill's hint shows it.
pub(crate) fn shortcut_sidebar() -> &'static str {
    text!("shortcut.sidebar")
}

/// What assistive technology announces for the rail's +.
pub(crate) fn rail_add_server() -> &'static str {
    text!("rail.add_server")
}

/// How the keyboard moves a server in the rail.
pub(crate) fn rail_move_hint() -> &'static str {
    text!("rail.move_hint")
}

/// What assistive technology announces for the channel list.
pub(crate) fn channels_label() -> &'static str {
    text!("channels.label")
}

/// The channel list's group label, in capitals as the list shows it: text and call channels
/// together, in the server's order (`docs/design.md` §17.1).
pub(crate) fn channels_group() -> &'static str {
    text!("channels.group")
}

/// The server pill's ⇄, which opens the accounts on the server.
pub(crate) fn switch_account() -> &'static str {
    text!("server_card.switch_account")
}

/// The caption over a server's accounts, naming the server as given (the
/// caller writes it in capitals, as the catalog writes the rest).
pub(crate) fn accounts_on(server: &str) -> String {
    template!("accounts.title", "server" => server)
}

/// An account's row in the switch, for assistive technology.
pub(crate) fn account_row(name: &str, username: &str) -> String {
    template!("accounts.row", "name" => name, "username" => username)
}

/// The switch's last row: another account on this server.
pub(crate) fn add_account() -> &'static str {
    text!("accounts.add")
}

/// The server menu's item that asks to remove it.
pub(crate) fn remove_server() -> &'static str {
    text!("server_menu.remove")
}

/// What removing a server does, in its confirmation.
pub(crate) fn remove_body() -> &'static str {
    text!("remove.body")
}

/// Keeps the server.
pub(crate) fn remove_cancel() -> &'static str {
    text!("remove.cancel")
}

/// Removes the server.
pub(crate) fn remove_confirm() -> &'static str {
    text!("remove.confirm")
}

/// The server card's line naming the server's owner.
pub(crate) fn server_owner(name: &str) -> String {
    template!("server_card.owner", "name" => name)
}

/// An account's username as the account pill shows it.
pub(crate) fn account_handle(username: &str) -> String {
    template!("account.handle", "username" => username)
}

/// The removal confirmation's question, naming the server.
pub(crate) fn remove_title(server: &str) -> String {
    template!("remove.title", "server" => server)
}

/// What assistive technology adds for an unread channel or server.
pub(crate) fn badge_unread() -> &'static str {
    text!("badge.unread")
}

/// "3 mentions", for assistive technology.
pub(crate) fn badge_mentions(count: u64) -> String {
    plural!("badge.mentions", count)
}

/// "at least 3 mentions", when the SDK knows only a lower bound.
pub(crate) fn badge_mentions_at_least(count: u64) -> String {
    plural!("badge.mentions_at_least", count)
}

/// A count shown as a lower bound: "3+", and "99+" past the cap.
pub(crate) fn badge_count_more(count: u64) -> String {
    template!("badge.count_more", "count" => count)
}

/// A row's or tile's name followed by what its badge says.
pub(crate) fn badge_labelled(name: &str, badge: &str) -> String {
    template!("badge.labelled", "name" => name, "badge" => badge)
}

/// Direct's accounts list, grown from its ⇄: every account on every server.
pub(crate) fn direct_accounts() -> &'static str {
    text!("accounts.direct")
}

/// The server card's people line: "3 online · 12 people".
pub(crate) fn server_people(online: u64, count: u64) -> String {
    const KEY: PluralKey = PluralKey::named(catalog::PLURALS, "server_card.people");
    I18N.plural_format(KEY, count, &[("online", &online)])
}

/// What assistive technology announces for the card's address Copy.
pub(crate) fn copy_address() -> &'static str {
    text!("server_card.copy_address")
}

/// The card's address Copy just after a press.
pub(crate) fn address_copied() -> &'static str {
    text!("server_card.address_copied")
}

/// The caption over the card's channel modes, in capitals as the card
/// shows it (the caller writes it so).
pub(crate) fn server_card_notifications() -> &'static str {
    text!("server_card.notifications")
}

/// The card's last channel row, which sets every channel's mode.
pub(crate) fn all_channels() -> &'static str {
    text!("server_card.all_channels")
}

/// A channel's notification mode, as its row and menu name it.
pub(crate) fn notify_mode(mode: crate::server_list::NotifyMode) -> &'static str {
    match mode {
        crate::server_list::NotifyMode::All => text!("server_card.mode_all"),
        crate::server_list::NotifyMode::Mentions => text!("server_card.mode_mentions"),
        crate::server_list::NotifyMode::Off => text!("server_card.mode_off"),
    }
}

/// All channels' value while the channels' modes differ.
pub(crate) fn notify_mode_mixed() -> &'static str {
    text!("server_card.mode_mixed")
}

/// The card's Mark all as read.
pub(crate) fn mark_all_read() -> &'static str {
    text!("server_card.mark_read")
}

/// The line under Mark all as read when it failed.
pub(crate) fn mark_all_read_failed() -> &'static str {
    text!("server_card.mark_read_failed")
}
