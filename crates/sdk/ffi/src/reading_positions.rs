//! Coalesced durable saved anchors, independently observable from message-list publications.

use std::sync::Arc;

use papo_sdk_ui::sdk;

use crate::{
    error::FfiError, reading::FfiReadingPosition, session::FfiSession, subscription::Watch,
};

/// One admitted conversation's saved message anchor and opaque native offset.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelPosition {
    /// Stable backend channel UUID.
    pub channel_id: String,
    /// FULL-committed position; no pixel interpretation is imposed by the binding.
    pub position: FfiReadingPosition,
}

/// One coherent account publication of durable saved positions.
#[derive(Clone, uniffi::Record)]
pub struct FfiReadingPositions {
    /// Source connection epoch, for diagnostics and stale-state presentation.
    pub generation: u64,
    /// Monotonic SDK position publication sequence.
    pub version: u64,
    /// Current accessible channel anchors; a missing channel has no saved position.
    pub channels: Vec<FfiChannelPosition>,
}

/// Single-consumer pull over the existing SDK coalescing position watch.
#[derive(uniffi::Object)]
pub struct FfiReadingPositionsSubscription {
    updates: Watch<Arc<sdk::ReadingPositionsSnapshot>>,
}

#[uniffi::export]
impl FfiReadingPositionsSubscription {
    /// Returns the atomic initial image once, then changes; account closure ends observation.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiReadingPositions>, FfiError> {
        Ok(self.updates.next().await?.map(|value| FfiReadingPositions {
            generation: value.generation.get(),
            version: value.version,
            channels: value
                .channels
                .iter()
                .map(|(id, value)| FfiChannelPosition {
                    channel_id: id.to_string(),
                    position: FfiReadingPosition {
                        message_id: value.message_id.to_string(),
                        offset_units: value.offset_units,
                    },
                })
                .collect(),
        }))
    }

    /// Wakes a pending pull and immediately releases the source watch.
    pub fn cancel(&self) {
        self.updates.close();
    }
}

#[uniffi::export]
impl FfiSession {
    /// Observes durable position changes independently of timeline or unread publications.
    #[must_use]
    pub fn observe_reading_positions(&self) -> Arc<FfiReadingPositionsSubscription> {
        Arc::new(FfiReadingPositionsSubscription {
            updates: Watch::new(self.inner.subscribe_reading_positions()),
        })
    }
}
