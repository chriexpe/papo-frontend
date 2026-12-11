//! Read evidence, badges and saved positions; durable transitions and count policy remain in SDK.

use std::sync::Arc;

use papo_sdk_ui::sdk;

use crate::{
    error::FfiError, history_records::FfiChronologicalPoint, identity::parse_uuid,
    session::FfiSession,
};

/// Unread evidence preserves exact totals separately from lower bounds.
#[derive(Clone, uniffi::Enum)]
pub enum FfiUnreadCount {
    /// Complete known coverage.
    Exact {
        /// Complete unread count under current coverage evidence.
        count: u64,
    },
    /// At least this many; unknown history may contribute more.
    AtLeast {
        /// Proven lower bound without assuming unknown history is empty.
        count: u64,
    },
}

impl From<sdk::UnreadCount> for FfiUnreadCount {
    fn from(value: sdk::UnreadCount) -> Self {
        match value {
            sdk::UnreadCount::Exact(count) => Self::Exact { count },
            sdk::UnreadCount::AtLeast(count) => Self::AtLeast { count },
            _ => Self::AtLeast { count: 0 },
        }
    }
}

/// Shared durable cursor and coverage-derived state for one channel.
#[derive(Clone, uniffi::Record)]
pub struct FfiReadState {
    /// Furthest FULL-committed local visible point.
    pub local_point: Option<FfiChronologicalPoint>,
    /// Furthest resolved remote/confirmed-uploaded point.
    pub uploaded_point: Option<FfiChronologicalPoint>,
    /// Exact or lower-bound unread evidence.
    pub unread_count: FfiUnreadCount,
    /// First held unread message; no claim about unknown earlier gaps.
    pub first_unread_id: Option<String>,
}

impl From<&sdk::ReadState> for FfiReadState {
    fn from(value: &sdk::ReadState) -> Self {
        Self {
            local_point: value.local_point.map(Into::into),
            uploaded_point: value.uploaded_point.map(Into::into),
            unread_count: value.unread_count.into(),
            first_unread_id: value.first_unread.map(|id| id.to_string()),
        }
    }
}

/// SDK-selected eligible mention evidence, independent of ordinary unread state.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelBadges {
    /// Absent when evidence is insufficient, never coerced to false by the binding.
    pub has_unread: Option<bool>,
    /// Exact or lower-bound eligible triggers.
    pub mention_count: FfiUnreadCount,
    /// Whether the channel is an admitted direct conversation.
    pub direct_message: bool,
}

impl From<&sdk::ChannelBadges> for FfiChannelBadges {
    fn from(value: &sdk::ChannelBadges) -> Self {
        Self {
            has_unread: value.has_unread,
            mention_count: value.mention_count.into(),
            direct_message: value.direct_message,
        }
    }
}

/// Exact saved message anchor and the client's opaque offset units.
#[derive(Clone, uniffi::Record)]
pub struct FfiReadingPosition {
    /// Backend message identity; never a whole-list pixel scroll offset.
    pub message_id: String,
    /// Verbatim client offset; SDK does not interpret display units.
    pub offset_units: i64,
}

/// One channel's current reading state.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelReading {
    /// Backend channel identity.
    pub channel_id: String,
    /// Durable read evidence.
    pub state: FfiReadState,
}

/// Coalescing account-wide reading publication.
#[derive(Clone, uniffi::Record)]
pub struct FfiReadingSnapshot {
    /// Publication sequence in this session.
    pub version: u64,
    /// Owning connection epoch.
    pub generation: u64,
    /// Current channel states.
    pub channels: Vec<FfiChannelReading>,
}

/// Independent reading observation, suitable for account badges without rebuilding message rows.
#[derive(uniffi::Object)]
pub struct FfiReadingSubscription {
    updates: crate::subscription::Watch<Arc<sdk::ReadingSnapshot>>,
}

#[uniffi::export]
impl FfiReadingSubscription {
    /// Returns the atomic initial image once, followed by coalesced changes; ends on session closure.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiReadingSnapshot>, FfiError> {
        Ok(self.updates.next().await?.map(|value| FfiReadingSnapshot {
            version: value.version,
            generation: value.generation.get(),
            channels: value
                .channels
                .iter()
                .map(|(id, state)| FfiChannelReading {
                    channel_id: id.to_string(),
                    state: state.into(),
                })
                .collect(),
        }))
    }
    /// Cancels native observation immediately.
    pub fn cancel(&self) {
        self.updates.close();
    }
}

#[uniffi::export]
impl FfiSession {
    /// Observes shared read evidence; selected-channel identity never advances it.
    #[must_use]
    pub fn observe_reading(&self) -> Arc<FfiReadingSubscription> {
        Arc::new(FfiReadingSubscription {
            updates: crate::subscription::Watch::new(self.inner.subscribe_reading()),
        })
    }

    /// Reads a durable saved anchor for this account and channel.
    ///
    /// # Errors
    /// Returns `Closed` for a revoked session or `InvalidInput` for a malformed channel UUID.
    pub fn reading_position(
        &self,
        channel_id: &str,
    ) -> Result<Option<FfiReadingPosition>, FfiError> {
        if self.inner.is_closed() {
            return Err(FfiError::Closed);
        }
        let value = self.inner.reading_position(parse_uuid(channel_id)?);
        Ok(value.map(|position| FfiReadingPosition {
            message_id: position.message_id.to_string(),
            offset_units: position.offset_units,
        }))
    }

    /// Saves or clears the SDK-owned position. A cancelled await does not undo an admitted commit.
    ///
    /// # Errors
    /// Returns invalid-input errors for malformed channel or message UUIDs, or the
    /// SDK reading/storage/session failure if the durable position cannot be committed.
    pub async fn save_reading_position(
        &self,
        channel_id: String,
        position: Option<FfiReadingPosition>,
    ) -> Result<(), FfiReadingError> {
        let position = position
            .map(|position| {
                Ok::<_, FfiError>(sdk::ReadingPosition {
                    message_id: parse_uuid(&position.message_id)?,
                    offset_units: position.offset_units,
                })
            })
            .transpose()?;
        self.inner
            .save_reading_position(parse_uuid(&channel_id)?, position)
            .await
            .map_err(Into::into)
    }

    /// Deliberately marks known server-channel heads read; the SDK excludes direct conversations.
    ///
    /// # Errors
    /// Returns the shared reading, storage or session failure if the eligible heads
    /// cannot be committed under this account incarnation.
    pub async fn mark_all_read(&self) -> Result<u64, FfiReadingError> {
        self.inner
            .mark_all_read()
            .await
            .map(|count| count as u64)
            .map_err(Into::into)
    }

    /// Deliberately marks one server channel read up to its newest known message, by the
    /// rules of `mark_all_read`. Returns false when nothing was marked: already read, not one
    /// of the account's server channels (direct conversations included), or access being
    /// checked.
    ///
    /// # Errors
    /// Returns a malformed channel id, or the shared reading, storage or session failure if
    /// the mark cannot be committed under this account incarnation.
    pub async fn mark_channel_read(&self, channel_id: String) -> Result<bool, FfiReadingError> {
        self.inner
            .mark_channel_read(parse_uuid(&channel_id)?)
            .await
            .map_err(Into::into)
    }
}

/// Read persistence failures preserve revocation, temporary access uncertainty and storage outcomes.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiReadingError {
    /// Invalid exact message cursor.
    #[error("invalid read point")]
    InvalidPoint,
    /// A report used identities outside its publication.
    #[error("invalid visible report")]
    InvalidReport,
    /// History ownership or access failure.
    #[error("reading history unavailable")]
    History {
        /// Original typed history-access or lifetime failure.
        reason: crate::history_records::FfiHistoryFailure,
    },
    /// Storage, session or boundary failure.
    #[error("reading operation failed")]
    Failure {
        /// Sanitized storage, account-lifecycle or input failure.
        reason: FfiError,
    },
}

impl From<FfiError> for FfiReadingError {
    fn from(reason: FfiError) -> Self {
        Self::Failure { reason }
    }
}

impl From<sdk::ReadingError> for FfiReadingError {
    fn from(value: sdk::ReadingError) -> Self {
        match value {
            sdk::ReadingError::InvalidPoint => Self::InvalidPoint,
            sdk::ReadingError::InvalidReport => Self::InvalidReport,
            sdk::ReadingError::History(reason) => Self::History {
                reason: reason.into(),
            },
            sdk::ReadingError::Storage(reason) => Self::Failure {
                reason: reason.into(),
            },
            sdk::ReadingError::Session(reason) => Self::Failure {
                reason: reason.into(),
            },
            _ => Self::Failure {
                reason: FfiError::Unsupported,
            },
        }
    }
}
