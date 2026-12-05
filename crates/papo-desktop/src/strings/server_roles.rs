//! The strings of server settings' Roles and People and moderation (`docs/design.md` §8). The
//! catalog entries are `server.*` with the rest of server settings'. Drafts for Christian's
//! review (2026-12-03): the design drafted none for these pages.

use super::{I18N, Key, PluralKey, catalog, decimal};

/// "Roles"
pub(crate) fn server_roles() -> &'static str {
    text!("server.roles")
}

/// "Role"
pub(crate) fn server_role() -> &'static str {
    text!("server.role")
}

/// "People and moderation"
pub(crate) fn server_people_page() -> &'static str {
    text!("server.people_page")
}

/// "Create role"
pub(crate) fn server_create_role() -> &'static str {
    text!("server.create_role")
}

/// "Name"
pub(crate) fn server_role_name() -> &'static str {
    text!("server.role_name")
}

/// "Role name"
pub(crate) fn server_role_name_placeholder() -> &'static str {
    text!("server.role_name_placeholder")
}

/// "Colour"
pub(crate) fn server_role_colour() -> &'static str {
    text!("server.role_colour")
}

/// "People with this role"
pub(crate) fn server_role_people() -> &'static str {
    text!("server.role_people")
}

/// "Permissions"
pub(crate) fn server_permissions() -> &'static str {
    text!("server.permissions")
}

/// "This role's permissions aren't known yet, so it can't be changed here"
pub(crate) fn server_permissions_unknown() -> &'static str {
    text!("server.permissions_unknown")
}

/// "Delete role"
pub(crate) fn server_delete_role() -> &'static str {
    text!("server.delete_role")
}

/// "Delete {{name}}?"
pub(crate) fn server_delete_role_question(name: &str) -> String {
    template!("server.delete_role_question", "name" => name)
}

/// "{{count}} people lose it"
pub(crate) fn server_delete_role_sub(count: usize) -> String {
    plural!(
        "server.delete_role_sub",
        u64::try_from(count).unwrap_or(u64::MAX)
    )
}

/// "{{count}} people"
pub(crate) fn server_people_count(count: usize) -> String {
    plural!(
        "server.people_count",
        u64::try_from(count).unwrap_or(u64::MAX)
    )
}

/// "No colour"
pub(crate) fn server_colour_none() -> &'static str {
    text!("server.colour_none")
}

/// "Custom colour"
pub(crate) fn server_colour_custom() -> &'static str {
    text!("server.colour_custom")
}

/// "Red"
pub(crate) fn server_colour_red() -> &'static str {
    text!("server.colour_red")
}

/// "Orange"
pub(crate) fn server_colour_orange() -> &'static str {
    text!("server.colour_orange")
}

/// "Yellow"
pub(crate) fn server_colour_yellow() -> &'static str {
    text!("server.colour_yellow")
}

/// "Green"
pub(crate) fn server_colour_green() -> &'static str {
    text!("server.colour_green")
}

/// "Teal"
pub(crate) fn server_colour_teal() -> &'static str {
    text!("server.colour_teal")
}

/// "Blue"
pub(crate) fn server_colour_blue() -> &'static str {
    text!("server.colour_blue")
}

/// "Indigo"
pub(crate) fn server_colour_indigo() -> &'static str {
    text!("server.colour_indigo")
}

/// "Purple"
pub(crate) fn server_colour_purple() -> &'static str {
    text!("server.colour_purple")
}

/// "Pink"
pub(crate) fn server_colour_pink() -> &'static str {
    text!("server.colour_pink")
}

/// "Grey"
pub(crate) fn server_colour_grey() -> &'static str {
    text!("server.colour_grey")
}

/// "Colour code"
pub(crate) fn server_colour_digits() -> &'static str {
    text!("server.colour_digits")
}

/// "Six hex digits, like #3E63DD"
pub(crate) fn server_colour_digits_sub() -> &'static str {
    text!("server.colour_digits_sub")
}

/// "Manage server"
pub(crate) fn server_perm_manage_server() -> &'static str {
    text!("server.perm_manage_server")
}

/// "Overview, emoji, the audit log, and banning people"
pub(crate) fn server_perm_manage_server_sub() -> &'static str {
    text!("server.perm_manage_server_sub")
}

/// "Manage channels"
pub(crate) fn server_perm_manage_channels() -> &'static str {
    text!("server.perm_manage_channels")
}

/// "Create, edit, order and delete channels, and set who gets in"
pub(crate) fn server_perm_manage_channels_sub() -> &'static str {
    text!("server.perm_manage_channels_sub")
}

/// "Manage roles"
pub(crate) fn server_perm_manage_roles() -> &'static str {
    text!("server.perm_manage_roles")
}

/// "Create and edit roles, and give or take them"
pub(crate) fn server_perm_manage_roles_sub() -> &'static str {
    text!("server.perm_manage_roles_sub")
}

/// "Manage webhooks"
pub(crate) fn server_perm_manage_webhooks() -> &'static str {
    text!("server.perm_manage_webhooks")
}

/// "Create, edit and revoke webhooks"
pub(crate) fn server_perm_manage_webhooks_sub() -> &'static str {
    text!("server.perm_manage_webhooks_sub")
}

/// "Ban members"
pub(crate) fn server_perm_ban_members() -> &'static str {
    text!("server.perm_ban_members")
}

/// "Not checked by this server yet: banning needs Manage server"
pub(crate) fn server_perm_ban_members_sub() -> &'static str {
    text!("server.perm_ban_members_sub")
}

/// "Pin messages"
pub(crate) fn server_perm_pin_message() -> &'static str {
    text!("server.perm_pin_message")
}

/// "Pin and unpin messages in the channels they read"
pub(crate) fn server_perm_pin_message_sub() -> &'static str {
    text!("server.perm_pin_message_sub")
}

/// "Mention everyone"
pub(crate) fn server_perm_everyone_message() -> &'static str {
    text!("server.perm_everyone_message")
}

/// "@everyone notifies the whole server"
pub(crate) fn server_perm_everyone_message_sub() -> &'static str {
    text!("server.perm_everyone_message_sub")
}

/// "Send attachments"
pub(crate) fn server_perm_send_attachment() -> &'static str {
    text!("server.perm_send_attachment")
}

/// "Attach files in channels; direct messages don't need it"
pub(crate) fn server_perm_send_attachment_sub() -> &'static str {
    text!("server.perm_send_attachment_sub")
}

/// "Search people"
pub(crate) fn server_search_people() -> &'static str {
    text!("server.search_people")
}

/// "Name, @username or ID"
pub(crate) fn server_search_people_placeholder() -> &'static str {
    text!("server.search_people_placeholder")
}

/// "Give {{role}}"
pub(crate) fn server_give_role(role: &str) -> String {
    template!("server.give_role", "role" => role)
}

/// "Give {{role}} to {{name}}"
pub(crate) fn server_give_role_spoken(role: &str, name: &str) -> String {
    template!("server.give_role_spoken", "role" => role, "name" => name)
}

/// "Take {{role}} from {{name}}"
pub(crate) fn server_take_role_spoken(role: &str, name: &str) -> String {
    template!("server.take_role_spoken", "role" => role, "name" => name)
}

/// "With this role — {{count}}"
pub(crate) fn server_role_holders(count: usize) -> String {
    template!("server.role_holders", "count" => count)
}

/// "Add"
pub(crate) fn server_add() -> &'static str {
    text!("server.add")
}

/// "Remove"
pub(crate) fn server_remove() -> &'static str {
    text!("server.remove")
}

/// "No one"
pub(crate) fn server_nobody() -> &'static str {
    text!("server.nobody")
}

/// "And {{count}} more: search to find them"
pub(crate) fn server_more_people(count: usize) -> String {
    plural!(
        "server.more_people",
        u64::try_from(count).unwrap_or(u64::MAX)
    )
}

/// "Members — {{count}}"
pub(crate) fn server_members_count(count: usize) -> String {
    template!("server.members_count", "count" => count)
}

/// "Banned — {{count}}"
pub(crate) fn server_banned_count(count: usize) -> String {
    template!("server.banned_count", "count" => count)
}

/// "Ban"
pub(crate) fn server_ban() -> &'static str {
    text!("server.ban")
}

/// "Ban {{name}}"
pub(crate) fn server_ban_spoken(name: &str) -> String {
    template!("server.ban_spoken", "name" => name)
}

/// "Ban {{name}}? … signed out too … you included if you share it." (the backend signs out
/// every account last seen on the banned person's network and refuses sign-ins from it)
pub(crate) fn server_ban_question(name: &str) -> String {
    template!("server.ban_question", "name" => name)
}

/// "Unban"
pub(crate) fn server_unban() -> &'static str {
    text!("server.unban")
}

/// "Unban {{name}}"
pub(crate) fn server_unban_spoken(name: &str) -> String {
    template!("server.unban_spoken", "name" => name)
}

/// "Owner"
pub(crate) fn server_owner_tag() -> &'static str {
    text!("server.owner_tag")
}

/// "You"
pub(crate) fn server_you() -> &'static str {
    text!("server.you")
}

/// "Colours and permissions"
pub(crate) fn server_roles_summary() -> &'static str {
    text!("server.roles_summary")
}

/// "Members and bans"
pub(crate) fn server_people_summary() -> &'static str {
    text!("server.people_summary")
}

/// "Not a colour: three or six hex digits, like #3E63DD"
pub(crate) fn server_colour_refused() -> &'static str {
    text!("server.colour_refused")
}

/// The role colour disc, spoken: what it is and how the keys move its dot.
pub(crate) fn server_colour_disc_spoken() -> &'static str {
    text!("server.colour_disc_spoken")
}

/// The role colour's dot, spoken: "Role colour, hue 256°, vividness 60%".
pub(crate) fn server_colour_dot_spoken(hue_degrees: f32, vividness: f32) -> String {
    template!(
        "server.colour_dot_spoken",
        "hue" => decimal(hue_degrees, 0),
        "percent" => decimal(vividness * 100.0, 0)
    )
}
