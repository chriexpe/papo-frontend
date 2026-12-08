//! Atomic people lists followed by ordered shared SDK edits, without eager profile hydration.
use crate::people_records::{FfiMemberItem, FfiProfileItem, FfiRoleLabel};
use crate::{error::FfiError, identity::parse_uuid, session::FfiSession, subscription::PullStream};
use papo_sdk_ui as ui;
use std::sync::Arc;

crate::list_diff::define_list_diff!(FfiMemberDiff, FfiMemberItem);
/// Atomic baseline for this people list.
#[derive(Clone, uniffi::Record)]
pub struct FfiMemberSnapshot {
    /// Projection sequence of this initial image.
    pub version: u64,
    /// Connection epoch supplying the metadata.
    pub generation: u64,
    /// Admitted members in shared display order.
    pub items: Vec<FfiMemberItem>,
}
/// One ordered diff batch from the shared projection.
#[derive(Clone, uniffi::Record)]
pub struct FfiMemberUpdate {
    /// Projection sequence after the entire batch.
    pub version: u64,
    /// Connection epoch after the entire batch.
    pub generation: u64,
    /// Ordered edits; apply together before publishing the new stamp.
    pub diffs: Vec<FfiMemberDiff>,
}
/// Single-consumer list observation, bound to the creating account incarnation.
#[derive(uniffi::Object)]
pub struct FfiMemberSubscription {
    initial: FfiMemberSnapshot,
    stream: PullStream<ui::PeopleListUpdate<ui::MemberItem>>,
}
impl FfiMemberSubscription {
    fn new(value: ui::PeopleListSubscription<ui::MemberItem>) -> Arc<Self> {
        Arc::new(Self {
            initial: FfiMemberSnapshot {
                version: value.version,
                generation: value.generation.get(),
                items: value
                    .snapshot
                    .iter()
                    .map(|item| item.as_ref().into())
                    .collect(),
            },
            stream: PullStream::new(value.stream),
        })
    }
}
#[uniffi::export]
impl FfiMemberSubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiMemberSnapshot {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiMemberUpdate>, FfiError> {
        Ok(self.stream.next().await?.map(|value| FfiMemberUpdate {
            version: value.version,
            generation: value.generation.get(),
            diffs: value
                .diffs
                .into_iter()
                .map(|diff| FfiMemberDiff::map(diff, |item| item.as_ref().into()))
                .collect(),
        }))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}

crate::list_diff::define_list_diff!(FfiProfileDiff, FfiProfileItem);
/// Atomic baseline for this people list.
#[derive(Clone, uniffi::Record)]
pub struct FfiProfileSnapshot {
    /// Projection sequence of this initial image.
    pub version: u64,
    /// Connection epoch supplying the profile evidence.
    pub generation: u64,
    /// Loaded profile metadata; observation itself performs no hydration.
    pub items: Vec<FfiProfileItem>,
}
/// One ordered diff batch from the shared projection.
#[derive(Clone, uniffi::Record)]
pub struct FfiProfileUpdate {
    /// Projection sequence after this batch.
    pub version: u64,
    /// Connection epoch supplying these profiles.
    pub generation: u64,
    /// Ordered shared profile edits.
    pub diffs: Vec<FfiProfileDiff>,
}
/// Single-consumer list observation, bound to the creating account incarnation.
#[derive(uniffi::Object)]
pub struct FfiProfileSubscription {
    initial: FfiProfileSnapshot,
    stream: PullStream<ui::PeopleListUpdate<ui::ProfileItem>>,
}
impl FfiProfileSubscription {
    fn new(value: ui::PeopleListSubscription<ui::ProfileItem>) -> Arc<Self> {
        Arc::new(Self {
            initial: FfiProfileSnapshot {
                version: value.version,
                generation: value.generation.get(),
                items: value
                    .snapshot
                    .iter()
                    .map(|item| item.as_ref().into())
                    .collect(),
            },
            stream: PullStream::new(value.stream),
        })
    }
}
#[uniffi::export]
impl FfiProfileSubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiProfileSnapshot {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiProfileUpdate>, FfiError> {
        Ok(self.stream.next().await?.map(|value| FfiProfileUpdate {
            version: value.version,
            generation: value.generation.get(),
            diffs: value
                .diffs
                .into_iter()
                .map(|diff| FfiProfileDiff::map(diff, |item| item.as_ref().into()))
                .collect(),
        }))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}

crate::list_diff::define_list_diff!(FfiRoleDiff, FfiRoleLabel);
/// Atomic baseline for this people list.
#[derive(Clone, uniffi::Record)]
pub struct FfiRoleSnapshot {
    /// Projection sequence of this initial image.
    pub version: u64,
    /// Connection epoch supplying role evidence.
    pub generation: u64,
    /// Role labels in shared summary order.
    pub items: Vec<FfiRoleLabel>,
}
/// One ordered diff batch from the shared projection.
#[derive(Clone, uniffi::Record)]
pub struct FfiRoleUpdate {
    /// Projection sequence after this batch.
    pub version: u64,
    /// Connection epoch supplying these roles.
    pub generation: u64,
    /// Ordered shared role edits.
    pub diffs: Vec<FfiRoleDiff>,
}
/// Single-consumer list observation, bound to the creating account incarnation.
#[derive(uniffi::Object)]
pub struct FfiRoleSubscription {
    initial: FfiRoleSnapshot,
    stream: PullStream<ui::PeopleListUpdate<ui::RoleLabel>>,
}
impl FfiRoleSubscription {
    fn new(value: ui::PeopleListSubscription<ui::RoleLabel>) -> Arc<Self> {
        Arc::new(Self {
            initial: FfiRoleSnapshot {
                version: value.version,
                generation: value.generation.get(),
                items: value
                    .snapshot
                    .iter()
                    .map(|item| item.as_ref().into())
                    .collect(),
            },
            stream: PullStream::new(value.stream),
        })
    }
}
#[uniffi::export]
impl FfiRoleSubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiRoleSnapshot {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiRoleUpdate>, FfiError> {
        Ok(self.stream.next().await?.map(|value| FfiRoleUpdate {
            version: value.version,
            generation: value.generation.get(),
            diffs: value
                .diffs
                .into_iter()
                .map(|diff| FfiRoleDiff::map(diff, |item| item.as_ref().into()))
                .collect(),
        }))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}

#[uniffi::export]
impl FfiSession {
    /// Observes shared lightweight roster rows; does not fetch full profiles.
    #[must_use]
    pub fn observe_members(&self) -> Arc<FfiMemberSubscription> {
        FfiMemberSubscription::new(ui::PeopleService::new(self.inner.clone()).members())
    }
    /// Observes this account's confirmed blocked-person rows.
    #[must_use]
    pub fn observe_blocks(&self) -> Arc<FfiMemberSubscription> {
        FfiMemberSubscription::new(ui::PeopleService::new(self.inner.clone()).blocks())
    }
    /// Observes profiles already admitted by explicit shared profile requests.
    #[must_use]
    pub fn observe_profiles(&self) -> Arc<FfiProfileSubscription> {
        FfiProfileSubscription::new(ui::PeopleService::new(self.inner.clone()).profiles())
    }
    /// Observes confirmed shared role labels in source order.
    #[must_use]
    pub fn observe_roles(&self) -> Arc<FfiRoleSubscription> {
        FfiRoleSubscription::new(ui::PeopleService::new(self.inner.clone()).roles())
    }
    /// Requests only named people. Profile-list observations deliver the admitted metadata.
    ///
    /// # Errors
    /// Returns invalid-input errors for malformed person UUIDs, or the SDK session,
    /// transport or supersession error when the requested profiles cannot be admitted.
    pub async fn load_profiles(&self, user_ids: Vec<String>) -> Result<u64, FfiError> {
        let ids = user_ids
            .iter()
            .map(|id| parse_uuid(id))
            .collect::<Result<Vec<_>, _>>()?;
        ui::PeopleService::new(self.inner.clone())
            .load_profiles(&ids)
            .await
            .map(|value| value.generation.get())
            .map_err(Into::into)
    }
}
