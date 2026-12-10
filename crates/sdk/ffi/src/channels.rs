//! Observable channel projections; all metadata admission, unread evidence and ordering remain in SDK UI.

use std::sync::Arc;

use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;

use crate::{
    error::FfiError,
    reading::{FfiChannelBadges, FfiReadState},
    session::FfiSession,
    subscription::PullStream,
};

/// Channel kind admitted by the SDK.
#[derive(Clone, uniffi::Enum)]
pub enum FfiChannelKind {
    /// Text conversation.
    Text,
    /// Voice room.
    Voice,
    /// Category grouping.
    Category,
}

impl From<sdk::ChannelKind> for FfiChannelKind {
    fn from(value: sdk::ChannelKind) -> Self {
        match value {
            sdk::ChannelKind::Text => Self::Text,
            sdk::ChannelKind::Voice => Self::Voice,
            sdk::ChannelKind::Category => Self::Category,
        }
    }
}

/// One SDK channel row with its shared reading and badge evidence.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelItem {
    /// Stable backend identity.
    pub id: String,
    /// Backend name, without fallback wording.
    pub name: Option<String>,
    /// Admitted channel kind.
    pub kind: FfiChannelKind,
    /// Backend ordering metadata; list order is already supplied by the SDK.
    pub position: Option<i64>,
    /// Admitted parent category UUID, when supplied; no hierarchy is inferred by the binding.
    pub parent_id: Option<String>,
    /// Backend description.
    pub topic: Option<String>,
    /// Exact backend timestamp.
    pub created_at: Option<String>,
    /// Exact admitted backend account policy; absence and unknown values are not defaults.
    pub notification_settings: Option<String>,
    /// Absent until this generation has verified read evidence.
    pub unread: Option<FfiReadState>,
    /// Shared notification-policy eligibility and count evidence.
    pub badges: Option<FfiChannelBadges>,
}

impl From<&ui::ChannelListItem> for FfiChannelItem {
    fn from(value: &ui::ChannelListItem) -> Self {
        Self {
            id: value.id.to_string(),
            name: value.name.clone(),
            kind: value.kind.into(),
            position: value.position,
            parent_id: value.parent_id.map(|id| id.to_string()),
            topic: value.topic.clone(),
            created_at: value.created_at.clone(),
            notification_settings: value
                .notification_settings
                .as_ref()
                .map(|mode| mode.as_str().to_owned()),
            unread: value.unread.as_ref().map(Into::into),
            badges: value.badges.as_deref().map(Into::into),
        }
    }
}

crate::list_diff::define_list_diff!(FfiChannelDiff, FfiChannelItem);

/// Atomic initial channel list.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelSnapshot {
    /// Projection sequence.
    pub version: u64,
    /// Connection epoch of this image.
    pub generation: u64,
    /// Backend rows in admitted order.
    pub items: Vec<FfiChannelItem>,
}

/// One sequential batch, committed to the foreign view before adopting the new stamp.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelUpdate {
    /// New projection sequence.
    pub version: u64,
    /// New connection epoch.
    pub generation: u64,
    /// Apply in order as one batch; Reset replaces the complete list.
    pub diffs: Vec<FfiChannelDiff>,
}

/// One channel-list observer bound to the original SDK session.
#[derive(uniffi::Object)]
pub struct FfiChannelSubscription {
    initial: FfiChannelSnapshot,
    stream: PullStream<ui::ChannelListUpdate>,
}

#[uniffi::export]
impl FfiChannelSubscription {
    /// Returns the initial image captured atomically with stream establishment.
    pub fn snapshot(&self) -> FfiChannelSnapshot {
        self.initial.clone()
    }
    /// Awaits an ordered SDK batch. No additional callback queue is created.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiChannelUpdate>, FfiError> {
        Ok(self.stream.next().await?.map(|update| FfiChannelUpdate {
            version: update.version,
            generation: update.generation.get(),
            diffs: update
                .diffs
                .into_iter()
                .map(|diff| FfiChannelDiff::map(diff, |item| item.as_ref().into()))
                .collect(),
        }))
    }
    /// Drops its source watches, including when no await is active.
    pub fn cancel(&self) {
        self.stream.close();
    }
}

#[uniffi::export]
impl FfiSession {
    /// Observes admitted channels and independent shared read/badge overlays.
    #[must_use]
    pub fn observe_channels(&self) -> Arc<FfiChannelSubscription> {
        let subscription = ui::ChannelListService::new(self.inner.clone()).subscribe();
        Arc::new(FfiChannelSubscription {
            initial: FfiChannelSnapshot {
                version: subscription.version,
                generation: subscription.generation.get(),
                items: subscription
                    .snapshot
                    .iter()
                    .map(|item| item.as_ref().into())
                    .collect(),
            },
            stream: PullStream::new(subscription.stream),
        })
    }
}
