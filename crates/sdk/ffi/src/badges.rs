//! Rail badge evidence is shared across accounts and includes unknown/lower-bound parts.
use crate::{
    client::FfiClient, error::FfiError, identity::FfiAccountId, reading::FfiUnreadCount,
    subscription::PullStream,
};
use papo_sdk_ui as ui;
use std::sync::Arc;
/// Shared aggregate retaining incomplete mention and unread evidence.
#[derive(Clone, uniffi::Record)]
pub struct FfiBadgeAggregate {
    /// Exact or lower-bound eligible mention count.
    pub mention_count: FfiUnreadCount,
    /// Absent when unread evidence remains unknown.
    pub has_unread: Option<bool>,
}
impl From<&ui::BadgeAggregate> for FfiBadgeAggregate {
    fn from(value: &ui::BadgeAggregate) -> Self {
        Self {
            mention_count: value.mention_count.into(),
            has_unread: value.has_unread,
        }
    }
}
/// Account badge evidence for the rail and its channel/direct partitions.
#[derive(Clone, uniffi::Record)]
pub struct FfiAccountBadges {
    /// Shared aggregate across all admitted conversations.
    pub all: FfiBadgeAggregate,
    /// Aggregate for server channels.
    pub channels: FfiBadgeAggregate,
    /// Aggregate for direct conversations.
    pub dms: FfiBadgeAggregate,
}
impl From<&ui::AccountBadges> for FfiAccountBadges {
    fn from(value: &ui::AccountBadges) -> Self {
        Self {
            all: (&value.all).into(),
            channels: (&value.channels).into(),
            dms: (&value.dms).into(),
        }
    }
}
/// Badge evidence scoped to one exact account.
#[derive(Clone, uniffi::Record)]
pub struct FfiAccountBadgeEntry {
    /// Source account identity.
    pub account: FfiAccountId,
    /// Shared account badge partitions.
    pub badges: FfiAccountBadges,
}
/// Shared aggregation across visible accounts on one server.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerBadgeEntry {
    /// Stable saved-server identity.
    pub server_id: String,
    /// Aggregated account badge partitions, preserving lower bounds.
    pub badges: FfiAccountBadges,
}
/// One immutable rail badge publication.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerBadgeView {
    /// Shared badge projection sequence.
    pub version: u64,
    /// Current per-account aggregates.
    pub accounts: Vec<FfiAccountBadgeEntry>,
    /// Current per-server aggregates.
    pub servers: Vec<FfiServerBadgeEntry>,
}
/// Immutable SDK aggregate supports the exact subset of accounts shown by a native Direct entry.
#[derive(uniffi::Object)]
pub struct FfiServerBadges {
    version: u64,
    inner: ui::ServerBadgesSnapshot,
}
#[uniffi::export]
impl FfiServerBadges {
    /// Returns one coherent image of this shared projection.
    #[must_use]
    pub fn snapshot(&self) -> FfiServerBadgeView {
        FfiServerBadgeView {
            version: self.version,
            accounts: self
                .inner
                .accounts
                .iter()
                .map(|(id, badges)| FfiAccountBadgeEntry {
                    account: (*id).into(),
                    badges: badges.as_ref().into(),
                })
                .collect(),
            servers: self
                .inner
                .servers
                .iter()
                .map(|(id, badges)| FfiServerBadgeEntry {
                    server_id: id.to_string(),
                    badges: badges.as_ref().into(),
                })
                .collect(),
        }
    }
    /// Aggregates badges for the deduplicated accounts actually shown by the native Direct entry.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if a supplied account identity is malformed.
    pub fn direct_messages(
        &self,
        accounts: Vec<FfiAccountId>,
    ) -> Result<FfiBadgeAggregate, FfiError> {
        let mut accounts = accounts
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<Vec<papo_sdk_ui::sdk::AccountId>, _>>()?;
        accounts.sort_unstable();
        accounts.dedup();
        Ok((&self.inner.direct_messages(&accounts)).into())
    }
}
/// Pull observation of shared aggregate badge changes.
#[derive(uniffi::Object)]
pub struct FfiServerBadgeSubscription {
    initial: Arc<FfiServerBadges>,
    stream: PullStream<ui::ServerBadgesUpdate>,
}
#[uniffi::export]
impl FfiServerBadgeSubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> Arc<FfiServerBadges> {
        Arc::clone(&self.initial)
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<Arc<FfiServerBadges>>, FfiError> {
        Ok(self.stream.next().await?.map(|value| {
            Arc::new(FfiServerBadges {
                version: value.version,
                inner: value.snapshot,
            })
        }))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiClient {
    /// Observes shared account and server badge aggregates without opening histories.
    pub fn observe_server_badges(&self) -> Arc<FfiServerBadgeSubscription> {
        let value = ui::ServerListService::new(self.handle.clone()).subscribe_badges();
        Arc::new(FfiServerBadgeSubscription {
            initial: Arc::new(FfiServerBadges {
                version: value.version,
                inner: value.snapshot,
            }),
            stream: PullStream::new(value.stream),
        })
    }
}
