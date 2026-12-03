//! The strings of server settings' Audit log (`docs/design.md` §8): the page, its filters and
//! its sentences. A sentence's `{{actor}}`, `{{target}}`, `{{channel}}`, `{{role}}`, `{{name}}`
//! and `{{file}}` are left in: `settings::audit_words` fills them with pieces (people in bold,
//! channels as links). Drafts for Christian's review (2026-12-03).

use super::{I18N, Key, catalog};

/// "Audit log"
pub(crate) fn server_audit() -> &'static str {
    text!("server.audit")
}

/// "Who did what"
pub(crate) fn server_audit_summary() -> &'static str {
    text!("server.audit_summary")
}

/// "Nickname, @username or the start of an ID"
pub(crate) fn server_audit_person_placeholder() -> &'static str {
    text!("server.audit_person_placeholder")
}

/// "Person"
pub(crate) fn server_audit_search() -> &'static str {
    text!("server.audit_search")
}

/// "Deleted messages"
pub(crate) fn server_audit_chip_deleted() -> &'static str {
    text!("server.audit_chip_deleted")
}

/// "Type"
pub(crate) fn server_audit_chip_type() -> &'static str {
    text!("server.audit_chip_type")
}

/// "Channel"
pub(crate) fn server_audit_chip_channel() -> &'static str {
    text!("server.audit_chip_channel")
}

/// "Date"
pub(crate) fn server_audit_chip_date() -> &'static str {
    text!("server.audit_chip_date")
}

/// "Order"
pub(crate) fn server_audit_chip_order() -> &'static str {
    text!("server.audit_chip_order")
}

/// "Clear filters"
pub(crate) fn server_audit_clear() -> &'static str {
    text!("server.audit_clear")
}

/// "All"
pub(crate) fn server_audit_type_all() -> &'static str {
    text!("server.audit_type_all")
}

/// "Messages"
pub(crate) fn server_audit_type_messages() -> &'static str {
    text!("server.audit_type_messages")
}

/// "Channels"
pub(crate) fn server_audit_type_channels() -> &'static str {
    text!("server.audit_type_channels")
}

/// "Roles"
pub(crate) fn server_audit_type_roles() -> &'static str {
    text!("server.audit_type_roles")
}

/// "Members"
pub(crate) fn server_audit_type_members() -> &'static str {
    text!("server.audit_type_members")
}

/// "Server"
pub(crate) fn server_audit_type_server() -> &'static str {
    text!("server.audit_type_server")
}

/// "All channels"
pub(crate) fn server_audit_channel_all() -> &'static str {
    text!("server.audit_channel_all")
}

/// "Any date"
pub(crate) fn server_audit_date_any() -> &'static str {
    text!("server.audit_date_any")
}

/// "Today"
pub(crate) fn server_audit_date_today() -> &'static str {
    text!("server.audit_date_today")
}

/// "Last 7 days"
pub(crate) fn server_audit_date_week() -> &'static str {
    text!("server.audit_date_week")
}

/// "Last 30 days"
pub(crate) fn server_audit_date_month() -> &'static str {
    text!("server.audit_date_month")
}

/// "Newest first"
pub(crate) fn server_audit_order_newest() -> &'static str {
    text!("server.audit_order_newest")
}

/// "Oldest first"
pub(crate) fn server_audit_order_oldest() -> &'static str {
    text!("server.audit_order_oldest")
}

/// "Reading the audit log…"
pub(crate) fn server_audit_loading() -> &'static str {
    text!("server.audit_loading")
}

/// "Couldn't read the audit log. Try again"
pub(crate) fn server_audit_failed() -> &'static str {
    text!("server.audit_failed")
}

/// "No activity yet"
pub(crate) fn server_audit_none() -> &'static str {
    text!("server.audit_none")
}

/// "No activity matches these filters."
pub(crate) fn server_audit_none_filtered() -> &'static str {
    text!("server.audit_none_filtered")
}

/// "No activity matches these filters in these records."
pub(crate) fn server_audit_none_here() -> &'static str {
    text!("server.audit_none_here")
}

/// "Load earlier activity"
pub(crate) fn server_audit_more() -> &'static str {
    text!("server.audit_more")
}

/// "Load later activity"
pub(crate) fn server_audit_more_later() -> &'static str {
    text!("server.audit_more_later")
}

/// "Someone"
pub(crate) fn server_audit_someone() -> &'static str {
    text!("server.audit_someone")
}

/// "a channel"
pub(crate) fn server_audit_a_channel() -> &'static str {
    text!("server.audit_a_channel")
}

/// "a role"
pub(crate) fn server_audit_a_role() -> &'static str {
    text!("server.audit_a_role")
}

/// "a file"
pub(crate) fn server_audit_a_file() -> &'static str {
    text!("server.audit_a_file")
}

/// "{{actor}} sent a message in {{channel}}"
pub(crate) fn audit_message_sent() -> &'static str {
    text!("audit.message_sent")
}

/// "{{actor}} edited a message in {{channel}}"
pub(crate) fn audit_message_edited() -> &'static str {
    text!("audit.message_edited")
}

/// "{{actor}} deleted a message in {{channel}}"
pub(crate) fn audit_message_deleted() -> &'static str {
    text!("audit.message_deleted")
}

/// "A webhook sent a message in {{channel}}"
pub(crate) fn audit_webhook_sent() -> &'static str {
    text!("audit.webhook_sent")
}

/// "A webhook edited a message in {{channel}}"
pub(crate) fn audit_webhook_edited() -> &'static str {
    text!("audit.webhook_edited")
}

/// "A webhook deleted a message in {{channel}}"
pub(crate) fn audit_webhook_deleted() -> &'static str {
    text!("audit.webhook_deleted")
}

/// "{{actor}} pinned a message in {{channel}}"
pub(crate) fn audit_pinned() -> &'static str {
    text!("audit.pinned")
}

/// "{{actor}} unpinned a message in {{channel}}"
pub(crate) fn audit_unpinned() -> &'static str {
    text!("audit.unpinned")
}

/// "Moderation stopped a message by {{target}} in {{channel}}"
pub(crate) fn audit_blocked() -> &'static str {
    text!("audit.blocked")
}

/// "{{actor}} sent {{file}} in {{channel}}"
pub(crate) fn audit_uploaded() -> &'static str {
    text!("audit.uploaded")
}

/// "{{actor}} created {{channel}}"
pub(crate) fn audit_channel_created() -> &'static str {
    text!("audit.channel_created")
}

/// "{{actor}} changed {{channel}}"
pub(crate) fn audit_channel_updated() -> &'static str {
    text!("audit.channel_updated")
}

/// "{{actor}} deleted {{channel}}"
pub(crate) fn audit_channel_deleted() -> &'static str {
    text!("audit.channel_deleted")
}

/// "{{actor}} moved {{channel}}"
pub(crate) fn audit_channel_moved() -> &'static str {
    text!("audit.channel_moved")
}

/// "{{actor}} gave {{role}} access to a channel"
pub(crate) fn audit_access_given() -> &'static str {
    text!("audit.access_given")
}

/// "{{actor}} took away {{role}}'s access to a channel"
pub(crate) fn audit_access_removed() -> &'static str {
    text!("audit.access_removed")
}

/// "{{actor}} created the role {{role}}"
pub(crate) fn audit_role_created() -> &'static str {
    text!("audit.role_created")
}

/// "{{actor}} changed the role {{role}}"
pub(crate) fn audit_role_updated() -> &'static str {
    text!("audit.role_updated")
}

/// "{{actor}} deleted {{role}}"
pub(crate) fn audit_role_deleted() -> &'static str {
    text!("audit.role_deleted")
}

/// "{{actor}} gave {{role}} to {{target}}"
pub(crate) fn audit_role_given() -> &'static str {
    text!("audit.role_given")
}

/// "{{actor}} took {{role}} from {{target}}"
pub(crate) fn audit_role_taken() -> &'static str {
    text!("audit.role_taken")
}

/// "{{actor}} banned {{target}}"
pub(crate) fn audit_banned() -> &'static str {
    text!("audit.banned")
}

/// "{{actor}} let {{target}} back in"
pub(crate) fn audit_unbanned() -> &'static str {
    text!("audit.unbanned")
}

/// "{{actor}} reset {{target}}'s password"
pub(crate) fn audit_password_reset() -> &'static str {
    text!("audit.password_reset")
}

/// "{{actor}} changed their password"
pub(crate) fn audit_password_changed() -> &'static str {
    text!("audit.password_changed")
}

/// "{{actor}} joined the server"
pub(crate) fn audit_registered() -> &'static str {
    text!("audit.registered")
}

/// "{{actor}} changed their profile"
pub(crate) fn audit_own_profile() -> &'static str {
    text!("audit.own_profile")
}

/// "{{actor}} changed their photo"
pub(crate) fn audit_own_photo() -> &'static str {
    text!("audit.own_photo")
}

/// "{{actor}} changed their banner"
pub(crate) fn audit_own_banner() -> &'static str {
    text!("audit.own_banner")
}

/// "{{actor}} changed their status"
pub(crate) fn audit_own_status() -> &'static str {
    text!("audit.own_status")
}

/// "{{actor}} changed their settings"
pub(crate) fn audit_own_settings() -> &'static str {
    text!("audit.own_settings")
}

/// "{{actor}} signed out every connection"
pub(crate) fn audit_connections_all() -> &'static str {
    text!("audit.connections_all")
}

/// "{{actor}} signed out a connection"
pub(crate) fn audit_connection_one() -> &'static str {
    text!("audit.connection_one")
}

/// "{{actor}} added the emoji {{name}}"
pub(crate) fn audit_emoji_added() -> &'static str {
    text!("audit.emoji_added")
}

/// "{{actor}} deleted the emoji {{name}}"
pub(crate) fn audit_emoji_deleted() -> &'static str {
    text!("audit.emoji_deleted")
}

/// "{{actor}} deleted an emoji"
pub(crate) fn audit_emoji_deleted_unnamed() -> &'static str {
    text!("audit.emoji_deleted_unnamed")
}

/// "{{actor}} created the server {{name}}"
pub(crate) fn audit_server_created() -> &'static str {
    text!("audit.server_created")
}

/// "{{actor}} changed the server's settings"
pub(crate) fn audit_server_updated() -> &'static str {
    text!("audit.server_updated")
}

/// "{{actor}} made the webhook {{name}} in {{channel}}"
pub(crate) fn audit_webhook_made() -> &'static str {
    text!("audit.webhook_made")
}

/// "{{actor}} changed the webhook {{name}}"
pub(crate) fn audit_webhook_changed() -> &'static str {
    text!("audit.webhook_changed")
}

/// "{{actor}} revoked the webhook {{name}}"
pub(crate) fn audit_webhook_revoked() -> &'static str {
    text!("audit.webhook_revoked")
}

/// "{{actor}} did {{name}}"
pub(crate) fn audit_unknown() -> &'static str {
    text!("audit.unknown")
}

/// "someone": a person not named, after the sentence's start
pub(crate) fn server_audit_someone_else() -> &'static str {
    text!("server.audit_someone_else")
}

/// "something": a name the backend didn't keep
pub(crate) fn server_audit_something() -> &'static str {
    text!("server.audit_something")
}
