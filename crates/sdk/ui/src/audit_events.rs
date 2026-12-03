//! Audit log entries read as events every client phrases the same way: who acted, on whom, in
//! which channel, and what they did, typed from the backend's action code and the metadata it
//! records with each. Owns that reading and the action families the filters offer; the words,
//! the person filter and the drawing are the client's.
//!
//! What the pinned backend exposes: the actor's username (no id), the target user's id, and a
//! metadata map per action. A deleted channel, role or emoji carries no name, and a deleted
//! message no author or text, so those deeds hold `None`.

use papo_sdk::Uuid;
use papo_sdk::operations::audit::AuditLogEntry;
use serde_json::Value;

/// The families the Type filter offers, by action prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AuditFamily {
    /// `message.`, `media.`
    Messages,
    /// `channel.`
    Channels,
    /// `role.`, `user_role.`
    Roles,
    /// `user.`, `auth.`
    Members,
    /// `server.`, `emoji.`, `webhook.`
    Server,
}

impl AuditFamily {
    /// Every family, in the order the Type filter lists them.
    pub const ALL: [AuditFamily; 5] = [
        AuditFamily::Messages,
        AuditFamily::Channels,
        AuditFamily::Roles,
        AuditFamily::Members,
        AuditFamily::Server,
    ];

    /// The family of backend action `action`; none for one no family covers.
    #[must_use]
    pub fn of(action: &str) -> Option<AuditFamily> {
        let prefix = action.split('.').next().unwrap_or_default();
        match prefix {
            "message" | "media" => Some(AuditFamily::Messages),
            "channel" => Some(AuditFamily::Channels),
            "role" | "user_role" => Some(AuditFamily::Roles),
            "user" | "auth" => Some(AuditFamily::Members),
            "server" | "emoji" | "webhook" => Some(AuditFamily::Server),
            _ => None,
        }
    }
}

/// What was done to a message (or a channel, a role, a webhook): the shape most deeds share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Made (a message sent, a channel created, a webhook made).
    Created,
    /// Changed (a message edited).
    Updated,
    /// Removed (a message deleted, a webhook revoked).
    Deleted,
}

/// What was done, with what the backend recorded of it. A name is `None` when the backend
/// kept none (a deleted channel, role or emoji).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AuditDeed {
    /// A message sent, edited or deleted.
    Message {
        /// Sent, edited or deleted.
        change: Change,
        /// A webhook did it.
        by_webhook: bool,
    },
    /// A message pinned, or unpinned.
    Pin {
        /// Pinned rather than unpinned.
        pinned: bool,
    },
    /// A message the server's moderation stopped; its author is the target.
    MessageBlocked,
    /// A file sent with a message.
    Upload {
        /// The file's name as sent.
        filename: Option<String>,
    },
    /// A channel created, changed or deleted.
    Channel {
        /// Created, changed or deleted.
        change: Change,
        /// The channel's name then.
        name: Option<String>,
    },
    /// A channel moved in the list.
    ChannelMoved {
        /// The channel's name then.
        name: Option<String>,
    },
    /// A role's access to a channel given, or taken away.
    ChannelAccess {
        /// The role.
        role: Option<Uuid>,
        /// Taken away rather than given.
        removed: bool,
    },
    /// A role created, changed or deleted.
    Role {
        /// Created, changed or deleted.
        change: Change,
        /// The role's name then.
        name: Option<String>,
    },
    /// A role given to the target, or taken from them.
    RoleMember {
        /// The role.
        role: Option<Uuid>,
        /// Given rather than taken.
        given: bool,
    },
    /// The target banned, or let back in.
    Ban {
        /// Banned rather than let back in.
        banned: bool,
    },
    /// A password reset for the target (by a link, or from settings).
    PasswordReset,
    /// The actor's own password changed.
    PasswordChanged,
    /// The actor joined the server.
    Registered,
    /// The actor's own profile, photo, banner, status or settings changed.
    OwnAccount(AccountPart),
    /// Connections dropped.
    ConnectionsDropped {
        /// All of the target's rather than one.
        all: bool,
    },
    /// A custom emoji added or deleted.
    Emoji {
        /// Added rather than deleted.
        added: bool,
        /// The emoji's name then.
        name: Option<String>,
    },
    /// The server created or changed.
    Server {
        /// Created rather than changed.
        created: bool,
        /// The server's name then.
        name: Option<String>,
    },
    /// A webhook made, changed or revoked.
    Webhook {
        /// Made, changed or revoked.
        change: Change,
        /// The webhook's name.
        name: Option<String>,
    },
    /// An action this SDK doesn't know: its code.
    Unknown(String),
}

/// Which part of their own account the actor changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountPart {
    /// Their profile (names, about).
    Profile,
    /// Their photo.
    Photo,
    /// Their banner.
    Banner,
    /// Their status.
    Status,
    /// Their settings.
    Settings,
}

/// One audit log entry, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEvent {
    /// The entry's id, for keys.
    pub id: Option<Uuid>,
    /// When, in Unix microseconds; none when the time can't be read.
    pub at_us: Option<i64>,
    /// Who acted, by the username the backend kept; none when it kept none.
    pub actor: Option<String>,
    /// Whom it was done to, when someone.
    pub target: Option<Uuid>,
    /// The channel it happened in, when one.
    pub channel: Option<Uuid>,
    /// What was done.
    pub deed: AuditDeed,
    /// Its family, for the Type filter and its icon.
    pub family: Option<AuditFamily>,
    /// It removed something (a delete, a ban, a revoke, a dropped connection, a blocked
    /// message): drawn in red with a bin.
    pub removes: bool,
}

impl AuditEvent {
    /// Reads `entry`.
    #[must_use]
    pub fn of(entry: &AuditLogEntry) -> AuditEvent {
        let action = entry.action.as_deref().unwrap_or_default();
        let meta = Meta(entry.metadata.as_ref());
        let deed = deed(action, &meta);
        // The backend stands a placeholder username in for "no one" (a webhook's message, the
        // moderation's block): those deeds have no person acting.
        let by_system = matches!(
            deed,
            AuditDeed::Message {
                by_webhook: true,
                ..
            } | AuditDeed::MessageBlocked
        );
        AuditEvent {
            id: entry.id.as_deref().and_then(|id| Uuid::parse_str(id).ok()),
            at_us: entry.created_at.as_deref().and_then(micros),
            actor: entry
                .actor_username
                .clone()
                .filter(|name| !by_system && !name.trim().is_empty()),
            target: entry
                .target_user_id
                .as_deref()
                .and_then(|id| Uuid::parse_str(id).ok()),
            channel: meta.uuid("channel_id"),
            deed,
            family: AuditFamily::of(action),
            removes: removes(action),
        }
    }
}

/// Whether backend action `action` removes something.
fn removes(action: &str) -> bool {
    action.ends_with(".delete")
        || matches!(
            action,
            "user.ban" | "webhook.revoke" | "auth.connection_drop" | "message.moderation_blocked"
        )
}

/// What `action` did, with `meta`.
fn deed(action: &str, meta: &Meta<'_>) -> AuditDeed {
    let name = || meta.text("name");
    let by_webhook = meta.text("webhook_id").is_some();
    let message = |change| AuditDeed::Message { change, by_webhook };
    match action {
        "message.create" => message(Change::Created),
        "message.edit" => message(Change::Updated),
        "message.delete" => message(Change::Deleted),
        "message.pin" => AuditDeed::Pin { pinned: true },
        "message.unpin" => AuditDeed::Pin { pinned: false },
        "message.moderation_blocked" => AuditDeed::MessageBlocked,
        "media.upload" => AuditDeed::Upload {
            filename: meta.text("filename"),
        },
        "channel.create" => AuditDeed::Channel {
            change: Change::Created,
            name: name(),
        },
        "channel.update" => AuditDeed::Channel {
            change: Change::Updated,
            name: name(),
        },
        "channel.delete" => AuditDeed::Channel {
            change: Change::Deleted,
            name: name(),
        },
        "channel.move_position" => AuditDeed::ChannelMoved { name: name() },
        "channel.permissions_update" => AuditDeed::ChannelAccess {
            role: meta.uuid("role_id"),
            removed: meta.flag("removed"),
        },
        "role.create" => AuditDeed::Role {
            change: Change::Created,
            name: name(),
        },
        "role.update" => AuditDeed::Role {
            change: Change::Updated,
            name: name(),
        },
        "role.delete" => AuditDeed::Role {
            change: Change::Deleted,
            name: name(),
        },
        "user_role.assign" | "user_role.remove" => AuditDeed::RoleMember {
            role: meta.uuid("role_id"),
            given: action == "user_role.assign",
        },
        "user.ban" => AuditDeed::Ban { banned: true },
        "user.unban" => AuditDeed::Ban { banned: false },
        "user.reset_password" => AuditDeed::PasswordReset,
        "user.change_password" => AuditDeed::PasswordChanged,
        "user.register" => AuditDeed::Registered,
        "user.update_profile" => AuditDeed::OwnAccount(AccountPart::Profile),
        "user.update_avatar" => AuditDeed::OwnAccount(AccountPart::Photo),
        "user.update_banner" => AuditDeed::OwnAccount(AccountPart::Banner),
        "user.update_status" => AuditDeed::OwnAccount(AccountPart::Status),
        "user.update_settings" => AuditDeed::OwnAccount(AccountPart::Settings),
        "auth.connection_drop" => AuditDeed::ConnectionsDropped {
            all: meta.flag("all"),
        },
        "emoji.create" | "emoji.delete" => AuditDeed::Emoji {
            added: action == "emoji.create",
            name: name(),
        },
        "server.create" | "server.update" => AuditDeed::Server {
            created: action == "server.create",
            name: name(),
        },
        "webhook.create" => AuditDeed::Webhook {
            change: Change::Created,
            name: name(),
        },
        "webhook.update" => AuditDeed::Webhook {
            change: Change::Updated,
            name: name(),
        },
        "webhook.revoke" => AuditDeed::Webhook {
            change: Change::Deleted,
            name: name(),
        },
        other => AuditDeed::Unknown(other.to_owned()),
    }
}

/// An entry's metadata, read leniently: a value of another type is as good as none.
struct Meta<'a>(Option<&'a std::collections::BTreeMap<String, Value>>);

impl Meta<'_> {
    fn text(&self, key: &str) -> Option<String> {
        self.0?
            .get(key)?
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    }

    fn uuid(&self, key: &str) -> Option<Uuid> {
        self.text(key).and_then(|text| Uuid::parse_str(&text).ok())
    }

    fn flag(&self, key: &str) -> bool {
        self.0
            .and_then(|map| map.get(key))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }
}

/// An RFC 3339 time in Unix microseconds.
fn micros(time: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(time)
        .ok()
        .map(|at| at.timestamp_micros())
}

#[cfg(test)]
mod tests;
