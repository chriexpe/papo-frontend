//! Account/channel history paging and proven continuity; Timeline windows, items and read state live above it.

pub(crate) mod access;
mod authorship;
#[cfg(test)]
pub(crate) mod benchmark_fixture;
#[cfg(test)]
mod cache_fixture;
mod channel;
mod chunk_id;
#[cfg(test)]
mod chunk_identity_tests;
mod chunk_join;
#[cfg(test)]
mod chunk_reuse_tests;
mod contradiction;
#[cfg(test)]
mod contradiction_tests;
mod coverage;
#[cfg(test)]
mod coverage_tests;
mod diagnostics;
mod fetch;
#[cfg(test)]
mod layout_version_tests;
pub(crate) mod live;
mod live_edge;
mod merge;
mod message_key;
mod message_source;
pub use message_source::HistoryMessageObserver;
mod model;
mod mutations;
mod open;
pub(crate) mod operation_receipts;
mod ordering;
pub(crate) mod own_reactions;
mod persisted_layout;
mod persistence;
mod pins;
mod publication;
#[cfg(test)]
mod reaction_pin_tests;
#[cfg(test)]
mod read_mark_benchmark;
mod receipt;
pub(crate) mod reconnect;
#[cfg(test)]
mod reconnect_tests;
mod residency;
pub(crate) mod retention;
mod snapshot_query;
mod subscription;
#[cfg(test)]
mod subscription_handle_tests;
#[cfg(test)]
mod subscription_tests;
#[cfg(test)]
mod tests;
mod unscoped;

use crate::{CacheError, ClientError, Generation};
use papo_api::{HistoryCursor, HistoryOrder, wire::Message};
use std::sync::Arc;

pub use authorship::authored_by_other;
pub(crate) use authorship::person_author;
pub use channel::HistoryHandle;
pub(crate) use channel::HistoryStore;
pub use diagnostics::{HistoryBudget, HistoryDiagnostics, HistoryWork};
pub(crate) use message_key::validate_descending_page;
pub use message_key::{InvalidMessageKey, MessageKey, parse_message_timestamp_us};
pub use snapshot_query::{
    HistoryCoverage, HistoryRange, LocatedMessage, MessageLocator, ResolvedKey,
};
pub use subscription::{HistoryChunk, HistorySnapshot, HistorySubscription, HistoryUpdate};

/// Why a history handle can no longer access its channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HistoryClosedReason {
    /// Account removal, replacement, logout or shutdown revoked the session.
    AccountClosed,
    /// A fresh channel list no longer contains the channel.
    ChannelRemoved,
    /// The gateway reported channel deletion.
    ChannelDeleted,
    /// A history request was refused with HTTP 403.
    Forbidden,
    /// A history request returned HTTP 404.
    NotFound,
    /// Accepted resources (roles, overwrites, owner, DM access or blocks) no longer grant
    /// reading. This is the SDK's own evaluation, not a backend refusal.
    PermissionDenied,
}

/// Sanitized history failures. No identifiers, content or cursor text appear in diagnostics.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum HistoryError {
    /// The account or channel has been revoked.
    #[error("history handle closed: {0:?}")]
    Closed(HistoryClosedReason),
    /// No fresh channel-list reconciliation has authorized this channel yet.
    #[error("history channel has not been verified")]
    Unverified,
    /// A permission change was observed but the evidence needed to decide read access is
    /// missing or unattributable. Not terminal: the same handle and subscription resume
    /// once accepted evidence grants access again, and close if it denies it.
    #[error("history access is unknown until permissions are revalidated")]
    AccessUnknown,
    /// The requested page violates ordering, identity, precision or progress requirements.
    #[error("invalid history page")]
    InvalidPage,
    /// A reported snapshot version is no longer current.
    #[error("history snapshot superseded")]
    StaleSnapshot,
    /// The in-memory coverage layout broke an SDK invariant (for example two runs sharing one
    /// identity) and nothing was written. This is an SDK defect, not cache corruption: the
    /// stored history is unchanged and the account cache is never invalidated for it.
    #[error("history layout invariant violated")]
    Layout,
    /// Account-cache storage failed.
    #[error(transparent)]
    Cache(#[from] CacheError),
    /// Session generation, transport or lifecycle failed.
    #[error(transparent)]
    Session(ClientError),
}

impl HistoryError {
    /// The channel's access is closed or quarantined; work for it stops without failing
    /// unrelated channels or the connection.
    pub(crate) const fn is_sealed(&self) -> bool {
        matches!(self, Self::Closed(_) | Self::AccessUnknown)
    }
}

impl From<InvalidMessageKey> for HistoryError {
    fn from(_: InvalidMessageKey) -> Self {
        Self::InvalidPage
    }
}

impl From<ClientError> for HistoryError {
    fn from(error: ClientError) -> Self {
        match error {
            ClientError::Closed => Self::Closed(HistoryClosedReason::AccountClosed),
            error => Self::Session(error),
        }
    }
}

impl From<HistoryError> for ClientError {
    fn from(error: HistoryError) -> Self {
        match error {
            HistoryError::Session(error) => error,
            HistoryError::Cache(error) => Self::Cache(error),
            HistoryError::Closed(_) => Self::Closed,
            HistoryError::Layout => Self::HistoryLayout,
            HistoryError::Unverified
            | HistoryError::AccessUnknown
            | HistoryError::InvalidPage
            | HistoryError::StaleSnapshot => Self::ResourceData,
        }
    }
}

/// The authority used for this page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistorySource {
    /// Previously proven local history; freshness is reported separately.
    Cache,
    /// A server page merged in its requesting generation.
    Server,
}

/// An unknown range. The exact cursor can be passed back to the history handle to fill it.
#[derive(Clone)]
pub struct HistoryGap {
    /// Exact server boundary, excluded from the requested page.
    pub cursor: HistoryCursor,
    /// Direction that fills this gap.
    pub order: HistoryOrder,
}

/// A bounded raw history page; messages follow the requested direction, without duplicates.
/// Pins outside chronological coverage never appear here.
pub struct HistoryPage {
    /// Connection generation that requested this result.
    pub generation: Generation,
    /// Authoritative message payloads, at most the requested limit.
    pub messages: Vec<Arc<Message>>,
    /// Exact terminal request boundary, retained even if concurrent deletes removed every row.
    pub next_cursor: Option<HistoryCursor>,
    /// Cache or server origin.
    pub source: HistorySource,
    /// True when local coverage has not been revalidated in this generation.
    pub stale: bool,
    /// More messages may exist in this direction, including across an unknown gap.
    pub has_more: bool,
    /// An explicit unknown boundary encountered after these messages, if any.
    pub gap: Option<HistoryGap>,
}
