//! Shared online/offline member grouping as ordered batches, without full-roster marshalling on presence changes.
use crate::{
    activity::FfiPresenceMark, error::FfiError, people_records::FfiMemberItem, session::FfiSession,
    subscription::PullStream,
};
use papo_sdk_ui as ui;
use std::sync::Arc;
/// A shared member-pane row with separate presence and status evidence.
#[derive(Clone, uniffi::Record)]
pub struct FfiListedMember {
    /// Lightweight confirmed person metadata and ordered role labels.
    pub member: FfiMemberItem,
    /// Known current mark; absent remains unknown.
    pub presence: Option<FfiPresenceMark>,
    /// Current shared status text, when present.
    pub status_message: Option<String>,
}
impl From<&ui::ListedMember> for FfiListedMember {
    fn from(value: &ui::ListedMember) -> Self {
        Self {
            member: value.member.as_ref().into(),
            presence: value.presence.map(Into::into),
            status_message: value.status_message.clone(),
        }
    }
}
/// Presentation supported by current shared roster and presence evidence.
#[derive(Clone, uniffi::Enum)]
pub enum FfiMemberGroupKind {
    /// Reconciled roster is not available yet.
    Loading,
    /// Roster is known but current presence is unknown.
    Unsorted,
    /// Complete roster has current online/offline grouping evidence.
    Grouped,
}
impl From<ui::MemberGroupKind> for FfiMemberGroupKind {
    fn from(value: ui::MemberGroupKind) -> Self {
        match value {
            ui::MemberGroupKind::Loading => Self::Loading,
            ui::MemberGroupKind::Unsorted => Self::Unsorted,
            ui::MemberGroupKind::Grouped => Self::Grouped,
        }
    }
}
crate::list_diff::define_list_diff!(FfiListedMemberDiff, FfiListedMember);
/// Atomic baseline for all member groups and their presentation mode.
#[derive(Clone, uniffi::Record)]
pub struct FfiMemberGroupSnapshot {
    /// Sequence of this initial grouped projection.
    pub version: u64,
    /// Connection epoch of the admitted roster.
    pub generation: u64,
    /// Loading, unsorted or grouped presentation evidence.
    pub kind: FfiMemberGroupKind,
    /// Roster rows while presence is unknown.
    pub unsorted: Vec<FfiListedMember>,
    /// Available, Away and Busy rows in shared order.
    pub online: Vec<FfiListedMember>,
    /// Known Offline rows in shared order.
    pub offline: Vec<FfiListedMember>,
}
/// One atomic mode and three-list update from shared grouping.
#[derive(Clone, uniffi::Record)]
pub struct FfiMemberGroupUpdate {
    /// Sequence after applying all three edit lists.
    pub version: u64,
    /// Connection epoch after applying the batch.
    pub generation: u64,
    /// Presentation mode after the batch.
    pub kind: FfiMemberGroupKind,
    /// Ordered edits to the ungrouped roster.
    pub unsorted: Vec<FfiListedMemberDiff>,
    /// Ordered edits to current online rows.
    pub online: Vec<FfiListedMemberDiff>,
    /// Ordered edits to current offline rows.
    pub offline: Vec<FfiListedMemberDiff>,
}
/// Single-consumer pull of coherent member-group changes.
#[derive(uniffi::Object)]
pub struct FfiMemberGroupSubscription {
    initial: FfiMemberGroupSnapshot,
    stream: PullStream<ui::MemberGroupUpdate>,
}
#[uniffi::export]
impl FfiMemberGroupSubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiMemberGroupSnapshot {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiMemberGroupUpdate>, FfiError> {
        Ok(self.stream.next().await?.map(|value| FfiMemberGroupUpdate {
            version: value.version,
            generation: value.generation.get(),
            kind: value.kind.into(),
            unsorted: value
                .unsorted
                .into_iter()
                .map(|diff| FfiListedMemberDiff::map(diff, |row| row.as_ref().into()))
                .collect(),
            online: value
                .online
                .into_iter()
                .map(|diff| FfiListedMemberDiff::map(diff, |row| row.as_ref().into()))
                .collect(),
            offline: value
                .offline
                .into_iter()
                .map(|diff| FfiListedMemberDiff::map(diff, |row| row.as_ref().into()))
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
    /// Observes incremental shared member grouping without remapping the full roster for each presence tick.
    #[must_use]
    pub fn observe_member_groups(&self) -> Arc<FfiMemberGroupSubscription> {
        let value = ui::PeopleService::new(self.inner.clone())
            .member_groups()
            .changes();
        let snapshot = value.snapshot;
        Arc::new(FfiMemberGroupSubscription {
            initial: FfiMemberGroupSnapshot {
                version: snapshot.version,
                generation: snapshot.generation.get(),
                kind: snapshot.kind.into(),
                unsorted: snapshot
                    .unsorted
                    .iter()
                    .map(|row| row.as_ref().into())
                    .collect(),
                online: snapshot
                    .online
                    .iter()
                    .map(|row| row.as_ref().into())
                    .collect(),
                offline: snapshot
                    .offline
                    .iter()
                    .map(|row| row.as_ref().into())
                    .collect(),
            },
            stream: PullStream::new(value.stream),
        })
    }
}
