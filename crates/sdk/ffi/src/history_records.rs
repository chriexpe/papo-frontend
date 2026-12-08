//! Exact chronological identities and typed history failures; ordering and coverage stay in SDK.

use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;

/// Exact server cursor, with the timestamp preserved rather than rounded through a foreign date.
#[derive(Clone, uniffi::Record)]
pub struct FfiHistoryCursor {
    /// Exact server RFC 3339 timestamp.
    pub created_at: String,
    /// Backend message UUID.
    pub id: String,
}

impl From<&sdk::HistoryCursor> for FfiHistoryCursor {
    fn from(value: &sdk::HistoryCursor) -> Self {
        Self {
            created_at: value.created_at.clone(),
            id: value.id.clone(),
        }
    }
}

impl From<FfiHistoryCursor> for sdk::HistoryCursor {
    fn from(value: FfiHistoryCursor) -> Self {
        Self {
            created_at: value.created_at,
            id: value.id,
        }
    }
}

/// Exact tuple identity for chronological/read ordering.
#[derive(Clone, uniffi::Record)]
pub struct FfiChronologicalPoint {
    /// Signed Unix microseconds, preserving the server's full precision.
    pub created_at_us: i64,
    /// UUID tie breaker; clients never substitute lexicographic timestamp text.
    pub message_id: String,
}

impl From<sdk::MessageKey> for FfiChronologicalPoint {
    fn from(value: sdk::MessageKey) -> Self {
        Self {
            created_at_us: value.created_at_us,
            message_id: value.message_id.to_string(),
        }
    }
}

/// Typed terminal history revocation. A closed stream never revives on reconnect.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiHistoryClosedReason {
    /// Account removal, replacement, logout or client shutdown.
    AccountClosed,
    /// The reconciled list no longer contains the channel.
    ChannelRemoved,
    /// The gateway reported deletion.
    ChannelDeleted,
    /// Server HTTP 403.
    Forbidden,
    /// Server HTTP 404.
    NotFound,
    /// Fresh SDK permission evidence denies reading.
    PermissionDenied,
    /// A newer SDK reason this binding cannot classify.
    Other,
}

impl From<sdk::HistoryClosedReason> for FfiHistoryClosedReason {
    fn from(value: sdk::HistoryClosedReason) -> Self {
        match value {
            sdk::HistoryClosedReason::AccountClosed => Self::AccountClosed,
            sdk::HistoryClosedReason::ChannelRemoved => Self::ChannelRemoved,
            sdk::HistoryClosedReason::ChannelDeleted => Self::ChannelDeleted,
            sdk::HistoryClosedReason::Forbidden => Self::Forbidden,
            sdk::HistoryClosedReason::NotFound => Self::NotFound,
            sdk::HistoryClosedReason::PermissionDenied => Self::PermissionDenied,
            _ => Self::Other,
        }
    }
}

/// Sanitized failure preserving temporary unknown access separately from terminal revocation.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiHistoryFailure {
    /// Terminal channel/account revocation.
    Closed {
        /// Exact terminal reason published by the shared history owner.
        reason: FfiHistoryClosedReason,
    },
    /// Initial reconciliation has not verified the channel.
    Unverified,
    /// Permission inputs need revalidation; the handle can recover.
    AccessUnknown,
    /// Invalid chronological page or cursor.
    InvalidPage,
    /// Superseded publication evidence.
    StaleSnapshot,
    /// SDK coverage-layout invariant failure.
    Layout,
    /// Disposable account-cache failure.
    Cache,
    /// Session, request or connection failure.
    Session {
        /// Sanitized session, transport or connection failure.
        error: crate::error::FfiError,
    },
    /// A future failure category.
    Other,
}

impl From<sdk::HistoryError> for FfiHistoryFailure {
    fn from(value: sdk::HistoryError) -> Self {
        match value {
            sdk::HistoryError::Closed(reason) => Self::Closed {
                reason: reason.into(),
            },
            sdk::HistoryError::Unverified => Self::Unverified,
            sdk::HistoryError::AccessUnknown => Self::AccessUnknown,
            sdk::HistoryError::InvalidPage => Self::InvalidPage,
            sdk::HistoryError::StaleSnapshot => Self::StaleSnapshot,
            sdk::HistoryError::Layout => Self::Layout,
            sdk::HistoryError::Cache(_) => Self::Cache,
            sdk::HistoryError::Session(error) => Self::Session {
                error: error.into(),
            },
            _ => Self::Other,
        }
    }
}

/// Foreign timeline failure; diagnostic text contains no channel, message or server data.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiTimelineError {
    /// Canonical history failure.
    #[error("history operation failed")]
    History {
        /// Typed failure from the history capability used by this window.
        reason: FfiHistoryFailure,
    },
    /// Durable read failure.
    #[error("reading operation failed")]
    Reading {
        /// Typed failure while reading or committing durable position evidence.
        reason: crate::reading::FfiReadingError,
    },
    /// Outgoing observation could not be opened.
    #[error("outgoing observation failed")]
    Outgoing {
        /// Typed failure opening the account's existing outgoing observation.
        reason: crate::outgoing_errors::FfiOutgoingError,
    },
    /// Invalid foreign input, configuration or offset table.
    #[error("invalid timeline input")]
    InvalidInput,
    /// The cursor lacks an exact timestamp and UUID.
    #[error("invalid history cursor")]
    InvalidCursor,
    /// The timezone database cannot represent this exact instant.
    #[error("instant outside timezone range")]
    TimeZoneRange,
    /// The reported window stamp is no longer current or belongs to another window.
    #[error("timeline publication superseded")]
    StaleSnapshot,
    /// An uncached target cannot be resolved from the available backend contract.
    #[error("focused message is not held")]
    FocusMissing,
    /// The cached target is known deleted.
    #[error("anchor was deleted")]
    AnchorDeleted,
    /// Open the cached anchor in a focused window instead.
    #[error("anchor is outside the live window limit")]
    AnchorTooFar,
    /// The exact window capability is revoked.
    #[error("timeline closed")]
    Closed {
        /// Exact terminal reason published by the shared history owner.
        reason: FfiHistoryClosedReason,
    },
    /// The foreign owner explicitly released this window.
    #[error("timeline released")]
    Released,
    /// Publication numbering cannot advance.
    #[error("timeline version exhausted")]
    VersionExhausted,
    /// A page or single-consumer operation is already active.
    #[error("timeline operation is already active")]
    Busy,
    /// Explicit cancellation, without clearing any durable catch-up interval.
    #[error("timeline operation cancelled")]
    Cancelled,
    /// A future SDK failure category.
    #[error("timeline operation failed")]
    Other,
}

impl From<ui::TimelineError> for FfiTimelineError {
    fn from(value: ui::TimelineError) -> Self {
        match value {
            ui::TimelineError::History(error) => Self::History {
                reason: error.into(),
            },
            ui::TimelineError::Reading(reason) => Self::Reading {
                reason: reason.into(),
            },
            ui::TimelineError::Outgoing(reason) => Self::Outgoing {
                reason: reason.into(),
            },
            ui::TimelineError::InvalidCursor => Self::InvalidCursor,
            ui::TimelineError::InvalidConfig => Self::InvalidInput,
            ui::TimelineError::TimeZoneRange => Self::TimeZoneRange,
            ui::TimelineError::StaleSnapshot => Self::StaleSnapshot,
            ui::TimelineError::FocusMissing => Self::FocusMissing,
            ui::TimelineError::AnchorDeleted => Self::AnchorDeleted,
            ui::TimelineError::AnchorTooFar => Self::AnchorTooFar,
            ui::TimelineError::Closed(reason) => Self::Closed {
                reason: reason.into(),
            },
            ui::TimelineError::VersionExhausted => Self::VersionExhausted,
            ui::TimelineError::Busy => Self::Busy,
            ui::TimelineError::Cancelled => Self::Cancelled,
            _ => Self::Other,
        }
    }
}

impl From<sdk::HistoryError> for FfiTimelineError {
    fn from(value: sdk::HistoryError) -> Self {
        Self::History {
            reason: value.into(),
        }
    }
}
