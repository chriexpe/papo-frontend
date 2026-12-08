//! Typed shared audit presentation. The SDK UI interprets backend action codes and metadata;
//! native clients choose localized wording, icons and filters from these facts.

use papo_sdk_ui as ui;

/// The shared ordering and grouping of audit action families.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiAuditFamily {
    /// Message and media actions.
    Messages,
    /// Channel actions.
    Channels,
    /// Role and membership actions.
    Roles,
    /// User and authentication actions.
    Members,
    /// Server, emoji and webhook actions.
    Server,
}

impl From<ui::AuditFamily> for FfiAuditFamily {
    fn from(value: ui::AuditFamily) -> Self {
        match value {
            ui::AuditFamily::Messages => Self::Messages,
            ui::AuditFamily::Channels => Self::Channels,
            ui::AuditFamily::Roles => Self::Roles,
            ui::AuditFamily::Members => Self::Members,
            ui::AuditFamily::Server => Self::Server,
        }
    }
}

/// Whether the audited resource was created, changed or removed.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiAuditChange {
    /// A resource was created.
    Created,
    /// An existing resource changed.
    Updated,
    /// An existing resource was removed.
    Deleted,
}

impl From<ui::Change> for FfiAuditChange {
    fn from(value: ui::Change) -> Self {
        match value {
            ui::Change::Created => Self::Created,
            ui::Change::Updated => Self::Updated,
            ui::Change::Deleted => Self::Deleted,
        }
    }
}

/// Which part of the actor's own account changed.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiAuditAccountPart {
    /// Names or biography.
    Profile,
    /// Profile photo.
    Photo,
    /// Profile banner.
    Banner,
    /// Presence or status.
    Status,
    /// Account preferences.
    Settings,
}

impl From<ui::AccountPart> for FfiAuditAccountPart {
    fn from(value: ui::AccountPart) -> Self {
        match value {
            ui::AccountPart::Profile => Self::Profile,
            ui::AccountPart::Photo => Self::Photo,
            ui::AccountPart::Banner => Self::Banner,
            ui::AccountPart::Status => Self::Status,
            ui::AccountPart::Settings => Self::Settings,
        }
    }
}

/// What happened, including only names and identities that the backend actually retained.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAuditDeed {
    /// A message changed; webhook authorship is a shared SDK fact.
    Message {
        change: FfiAuditChange,
        by_webhook: bool,
    },
    /// A message was pinned or unpinned.
    Pin { pinned: bool },
    /// Moderation rejected a message.
    MessageBlocked,
    /// An attachment was uploaded.
    Upload { filename: Option<String> },
    /// A channel changed.
    Channel {
        change: FfiAuditChange,
        name: Option<String>,
    },
    /// A channel's ordering changed.
    ChannelMoved { name: Option<String> },
    /// A role's channel access changed.
    ChannelAccess { role: Option<String>, removed: bool },
    /// A role definition changed.
    Role {
        change: FfiAuditChange,
        name: Option<String>,
    },
    /// A member gained or lost a role.
    RoleMember { role: Option<String>, given: bool },
    /// A member was banned or unbanned.
    Ban { banned: bool },
    /// The target's password was reset.
    PasswordReset,
    /// The actor changed their own password.
    PasswordChanged,
    /// An account was registered.
    Registered,
    /// The actor changed their own account.
    OwnAccount { part: FfiAuditAccountPart },
    /// One or all connections were dropped.
    ConnectionsDropped { all: bool },
    /// A custom emoji was added or removed.
    Emoji { added: bool, name: Option<String> },
    /// A server was created or changed.
    Server { created: bool, name: Option<String> },
    /// A webhook was created, changed or revoked.
    Webhook {
        change: FfiAuditChange,
        name: Option<String>,
    },
    /// An action the current SDK does not interpret; the code is retained.
    Unknown { action: String },
    /// A newer SDK interpretation that this binding does not yet expose.
    Unsupported,
}

impl From<ui::AuditDeed> for FfiAuditDeed {
    fn from(value: ui::AuditDeed) -> Self {
        match value {
            ui::AuditDeed::Message { change, by_webhook } => Self::Message {
                change: change.into(),
                by_webhook,
            },
            ui::AuditDeed::Pin { pinned } => Self::Pin { pinned },
            ui::AuditDeed::MessageBlocked => Self::MessageBlocked,
            ui::AuditDeed::Upload { filename } => Self::Upload { filename },
            ui::AuditDeed::Channel { change, name } => Self::Channel {
                change: change.into(),
                name,
            },
            ui::AuditDeed::ChannelMoved { name } => Self::ChannelMoved { name },
            ui::AuditDeed::ChannelAccess { role, removed } => Self::ChannelAccess {
                role: role.map(|id| id.to_string()),
                removed,
            },
            ui::AuditDeed::Role { change, name } => Self::Role {
                change: change.into(),
                name,
            },
            ui::AuditDeed::RoleMember { role, given } => Self::RoleMember {
                role: role.map(|id| id.to_string()),
                given,
            },
            ui::AuditDeed::Ban { banned } => Self::Ban { banned },
            ui::AuditDeed::PasswordReset => Self::PasswordReset,
            ui::AuditDeed::PasswordChanged => Self::PasswordChanged,
            ui::AuditDeed::Registered => Self::Registered,
            ui::AuditDeed::OwnAccount(part) => Self::OwnAccount { part: part.into() },
            ui::AuditDeed::ConnectionsDropped { all } => Self::ConnectionsDropped { all },
            ui::AuditDeed::Emoji { added, name } => Self::Emoji { added, name },
            ui::AuditDeed::Server { created, name } => Self::Server { created, name },
            ui::AuditDeed::Webhook { change, name } => Self::Webhook {
                change: change.into(),
                name,
            },
            ui::AuditDeed::Unknown(action) => Self::Unknown { action },
            _ => Self::Unsupported,
        }
    }
}

/// Shared presentation facts for a raw audit entry.
#[derive(Clone, uniffi::Record)]
pub struct FfiAuditEvent {
    /// Parsed stable event identity, when valid.
    pub id: Option<String>,
    /// Timestamp in Unix microseconds, when valid.
    pub at_us: Option<i64>,
    /// The retained actor username; absent for actions attributed to the system.
    pub actor: Option<String>,
    /// Parsed target account identity, when present.
    pub target: Option<String>,
    /// Parsed channel identity, when present.
    pub channel: Option<String>,
    /// Shared interpretation of the action and its metadata.
    pub deed: FfiAuditDeed,
    /// Shared action family, when recognized.
    pub family: Option<FfiAuditFamily>,
    /// Whether this action removed something.
    pub removes: bool,
}

impl From<ui::AuditEvent> for FfiAuditEvent {
    fn from(value: ui::AuditEvent) -> Self {
        Self {
            id: value.id.map(|id| id.to_string()),
            at_us: value.at_us,
            actor: value.actor,
            target: value.target.map(|id| id.to_string()),
            channel: value.channel.map(|id| id.to_string()),
            deed: value.deed.into(),
            family: value.family.map(Into::into),
            removes: value.removes,
        }
    }
}

/// Filter families in the order defined by the shared SDK UI.
#[uniffi::export]
pub fn audit_families() -> Vec<FfiAuditFamily> {
    ui::AuditFamily::ALL.into_iter().map(Into::into).collect()
}
