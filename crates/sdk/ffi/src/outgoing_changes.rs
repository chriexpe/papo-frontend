//! Incremental committed outbox delivery: progress does not repeatedly serialize unchanged messages.

use crate::{
    error::FfiError,
    identity::FfiAccountId,
    outgoing::FfiOutgoing,
    outgoing_errors::FfiOutgoingError,
    outgoing_records::{
        FfiOperation, FfiOutgoingFault, FfiOutgoingSnapshot, FfiUploadProgress, upload_progress,
    },
    subscription::PullStream,
};
use papo_sdk_ui as ui;
use std::sync::{Arc, Mutex};

crate::list_diff::define_list_diff!(FfiOutgoingDiff, FfiOperation);

/// One shared list transition and its coherent ephemeral progress/fault overlay.
#[derive(Clone, uniffi::Record)]
pub struct FfiOutgoingUpdate {
    /// Exact owning account; None is the SDK's cleared image.
    pub account: Option<FfiAccountId>,
    /// Original SDK publication sequence, including coalesced skipped versions.
    pub version: u64,
    /// Ordered operation edits. Progress-only updates contain no operation payload.
    pub diffs: Vec<FfiOutgoingDiff>,
    /// Current transport-consumed bytes, never server receipt authority.
    pub upload_progress: Option<FfiUploadProgress>,
    /// SDK dispatcher fault independent of durable intent retention.
    pub fault: Option<FfiOutgoingFault>,
}

/// One atomic baseline and pull stream; no separate observer worker or growing queue.
#[derive(uniffi::Object)]
pub struct FfiOutgoingChanges {
    initial: Mutex<Option<FfiOutgoingSnapshot>>,
    stream: PullStream<ui::OutgoingListUpdate>,
}

#[uniffi::export]
impl FfiOutgoingChanges {
    /// Reads the initial committed image captured atomically with source registration.
    /// # Errors
    /// Returns `Closed` after explicit cancellation releases the baseline.
    pub fn snapshot(&self) -> Result<FfiOutgoingSnapshot, FfiError> {
        self.initial
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .cloned()
            .ok_or(FfiError::Closed)
    }

    /// Awaits shared sequential changes; state coalescing remains the core watch's contract.
    /// # Errors
    /// Returns `Busy` for overlapping reads. Closure is represented by `None`.
    pub async fn next(&self) -> Result<Option<FfiOutgoingUpdate>, FfiError> {
        Ok(self.stream.next().await?.map(|value| FfiOutgoingUpdate {
            account: value.snapshot.account.map(Into::into),
            version: value.snapshot.version,
            diffs: value
                .diffs
                .into_iter()
                .map(|diff| FfiOutgoingDiff::map(diff, |operation| operation.as_ref().into()))
                .collect(),
            upload_progress: upload_progress(&value.snapshot),
            fault: value.snapshot.fault.map(Into::into),
        }))
    }

    /// Immediately drops the source, including a parked foreign await that never repolls.
    pub fn cancel(&self) {
        self.stream.close();
        self.initial
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }
}

#[uniffi::export]
impl FfiOutgoing {
    /// Native list UIs should use incremental delivery to keep progress independent of payload size.
    /// # Errors
    /// Preserves the SDK's outbox storage or session failure while obtaining the atomic baseline.
    pub async fn observe_changes(&self) -> Result<Arc<FfiOutgoingChanges>, FfiOutgoingError> {
        let source = ui::OutgoingListService::new(self.inner.clone())
            .subscribe()
            .await?;
        Ok(Arc::new(FfiOutgoingChanges {
            initial: Mutex::new(Some(source.snapshot.as_ref().into())),
            stream: PullStream::new(source.stream),
        }))
    }
}
