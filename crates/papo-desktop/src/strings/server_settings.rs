//! The strings of server settings (`docs/design.md` §8, Server settings). The catalog entries
//! are `server.*` and the editor's `editor.server_image`. Drafts for Christian's review
//! (2026-12-03): the design drafted none for these pages.

use super::{I18N, Key, catalog};

/// "Server settings"
pub(crate) fn server_settings_title() -> &'static str {
    text!("server.settings")
}

/// "Unnamed"
pub(crate) fn server_unnamed() -> &'static str {
    text!("server.unnamed")
}

/// "Overview"
pub(crate) fn server_overview() -> &'static str {
    text!("server.overview")
}

/// "Name, image and access"
pub(crate) fn server_overview_summary() -> &'static str {
    text!("server.overview_summary")
}

/// "Server name"
pub(crate) fn server_name() -> &'static str {
    text!("server.name")
}

/// "Access"
pub(crate) fn server_access() -> &'static str {
    text!("server.access")
}

/// "Public"
pub(crate) fn server_access_public() -> &'static str {
    text!("server.access_public")
}

/// "Private"
pub(crate) fn server_access_private() -> &'static str {
    text!("server.access_private")
}

/// "Anyone with the address can make an account"
pub(crate) fn server_access_public_sub() -> &'static str {
    text!("server.access_public_sub")
}

/// "New accounts need the server password"
pub(crate) fn server_access_private_sub() -> &'static str {
    text!("server.access_private_sub")
}

/// "Server password"
pub(crate) fn server_settings_password() -> &'static str {
    text!("server.password")
}

/// "Set; changing it signs everyone out"
pub(crate) fn server_password_sub() -> &'static str {
    text!("server.password_sub")
}

/// "Saving signs everyone on {{server}} out, you too. Everyone signs in again with this password."
pub(crate) fn server_password_note(server: &str) -> String {
    template!("server.password_note", "server" => server)
}

/// "Make public"
pub(crate) fn server_make_public() -> &'static str {
    text!("server.make_public")
}

/// "Make {{server}} public?"
pub(crate) fn server_make_public_question(server: &str) -> String {
    template!("server.make_public_question", "server" => server)
}

/// "Removes the password and signs everyone out, you too"
pub(crate) fn server_signs_everyone_out() -> &'static str {
    text!("server.signs_everyone_out")
}

/// "Channels"
pub(crate) fn server_channels() -> &'static str {
    text!("server.channels")
}

/// "Channels and categories"
pub(crate) fn server_channels_summary() -> &'static str {
    text!("server.channels_summary")
}

/// "Channel"
pub(crate) fn server_channel() -> &'static str {
    text!("server.channel")
}

/// "New channel"
pub(crate) fn server_new_channel() -> &'static str {
    text!("server.new_channel")
}

/// "Create channel"
pub(crate) fn server_create_channel() -> &'static str {
    text!("server.create_channel")
}

/// "Create category"
pub(crate) fn server_create_category() -> &'static str {
    text!("server.create_category")
}

/// "Category name"
pub(crate) fn server_category_name() -> &'static str {
    text!("server.category_name")
}

/// "Name"
pub(crate) fn server_channel_name() -> &'static str {
    text!("server.channel_name")
}

/// "Topic"
pub(crate) fn server_channel_topic() -> &'static str {
    text!("server.channel_topic")
}

/// "No topic"
pub(crate) fn server_channel_no_topic() -> &'static str {
    text!("server.channel_no_topic")
}

/// "Type"
pub(crate) fn server_channel_type() -> &'static str {
    text!("server.channel_type")
}

/// "Category"
pub(crate) fn server_channel_category() -> &'static str {
    text!("server.channel_category")
}

/// "Text"
pub(crate) fn server_type_text() -> &'static str {
    text!("server.type_text")
}

/// "Voice"
pub(crate) fn server_type_voice() -> &'static str {
    text!("server.type_voice")
}

/// "Category"
pub(crate) fn server_type_category() -> &'static str {
    text!("server.type_category")
}

/// "None"
pub(crate) fn server_no_category() -> &'static str {
    text!("server.no_category")
}

/// "new-channel"
pub(crate) fn server_new_channel_placeholder() -> &'static str {
    text!("server.new_channel_placeholder")
}

/// "Give it a name first"
pub(crate) fn server_new_channel_needs_name() -> &'static str {
    text!("server.new_channel_needs_name")
}

/// "Create"
pub(crate) fn server_create() -> &'static str {
    text!("server.create")
}

/// "Access"
pub(crate) fn server_access_title() -> &'static str {
    text!("server.access_title")
}

/// "Everyone can read, write and join"
pub(crate) fn server_access_open() -> &'static str {
    text!("server.access_open")
}

/// "Deleting others' messages needs a role"
pub(crate) fn server_access_open_sub() -> &'static str {
    text!("server.access_open_sub")
}

/// "Limit to roles…"
pub(crate) fn server_limit_to_roles() -> &'static str {
    text!("server.limit_to_roles")
}

/// "Only the roles you list get in"
pub(crate) fn server_limit_to_roles_sub() -> &'static str {
    text!("server.limit_to_roles_sub")
}

/// "Add a role…"
pub(crate) fn server_add_role() -> &'static str {
    text!("server.add_role")
}

/// "Access · {{role}}"
pub(crate) fn server_access_role_first(role: &str) -> String {
    template!("server.access_role_first", "role" => role)
}

/// "Remove from this channel"
pub(crate) fn server_remove_role() -> &'static str {
    text!("server.remove_role")
}

/// "The channel opens to everyone again"
pub(crate) fn server_remove_last_role_sub() -> &'static str {
    text!("server.remove_last_role_sub")
}

/// "Read the channel"
pub(crate) fn server_access_read() -> &'static str {
    text!("server.access_read")
}

/// "Send messages"
pub(crate) fn server_access_send() -> &'static str {
    text!("server.access_send")
}

/// "Delete messages"
pub(crate) fn server_access_delete() -> &'static str {
    text!("server.access_delete")
}

/// "Connect to voice"
pub(crate) fn server_access_voice() -> &'static str {
    text!("server.access_voice")
}

/// "Delete"
pub(crate) fn server_delete() -> &'static str {
    text!("server.delete")
}

/// "Delete channel"
pub(crate) fn server_delete_channel() -> &'static str {
    text!("server.delete_channel")
}

/// "Delete category"
pub(crate) fn server_delete_category() -> &'static str {
    text!("server.delete_category")
}

/// "Delete {{channel}}?"
pub(crate) fn server_delete_channel_question(channel: &str) -> String {
    template!("server.delete_channel_question", "channel" => channel)
}

/// "Delete {{category}}?"
pub(crate) fn server_delete_category_question(category: &str) -> String {
    template!("server.delete_category_question", "category" => category)
}

/// "Its messages are deleted for everyone"
pub(crate) fn server_delete_channel_sub() -> &'static str {
    text!("server.delete_channel_sub")
}

/// "Its channels stay, outside any category"
pub(crate) fn server_delete_category_sub() -> &'static str {
    text!("server.delete_category_sub")
}

/// "Move {{name}} up"
pub(crate) fn server_move_up(name: &str) -> String {
    template!("server.move_up", "name" => name)
}

/// "Move {{name}} down"
pub(crate) fn server_move_down(name: &str) -> String {
    template!("server.move_down", "name" => name)
}

/// "Server image"
pub(crate) fn editor_server_image() -> &'static str {
    text!("editor.server_image")
}
