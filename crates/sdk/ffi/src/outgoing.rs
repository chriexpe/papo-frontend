//! Direct SDK outbox consumption; queue ordering, FULL admission and ambiguity stay in the SDK.

use crate::{
    error::FfiError,
    identity::parse_uuid,
    outgoing_errors::FfiOutgoingError,
    outgoing_payload::{FfiDraft, FfiDraftBody, FfiOperationKind, FfiOutgoingAttachment},
    outgoing_records::FfiOutgoingSnapshot,
    session::FfiSession,
    subscription::Watch,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiRetryDecision {
    DefiniteFailure,
    AcceptPossibleDuplicate,
}

#[derive(uniffi::Object)]
pub struct FfiOutgoing {
    pub(crate) inner: sdk::OutgoingService,
}

#[uniffi::export]
impl FfiSession {
    pub fn outgoing(&self) -> Arc<FfiOutgoing> {
        Arc::new(FfiOutgoing {
            inner: self.inner.outgoing(),
        })
    }
}

#[uniffi::export]
impl FfiOutgoing {
    /// Dropping the waiter is not a rollback. Observe the same local ID before deciding to retry.
    pub async fn enqueue(
        &self,
        channel_id: String,
        local_id: String,
        kind: FfiOperationKind,
        created_at_us: i64,
    ) -> Result<(), FfiOutgoingError> {
        Ok(self
            .inner
            .enqueue(
                parse_uuid(&channel_id)?,
                parse_uuid(&local_id)?,
                kind.try_into()?,
                sdk::UnixMicros(created_at_us),
            )
            .await?)
    }
    /// Exact-draft admission retains the captured draft until Sent. Interactive editors use FfiComposer.
    pub async fn enqueue_draft(
        &self,
        channel_id: String,
        local_id: String,
        revision: u64,
        created_at_us: i64,
    ) -> Result<(), FfiOutgoingError> {
        Ok(self
            .inner
            .enqueue_draft(
                parse_uuid(&channel_id)?,
                parse_uuid(&local_id)?,
                revision,
                sdk::UnixMicros(created_at_us),
            )
            .await?)
    }
    pub async fn observe(&self) -> Result<Arc<FfiOutgoingSubscription>, FfiOutgoingError> {
        Ok(Arc::new(FfiOutgoingSubscription {
            inner: Watch::new(self.inner.subscribe().await?),
        }))
    }

    /// Acquires one original attachment for an explicit preview or editing action, using the
    /// current account's current operation snapshot. `index` is zero-based in message attachment order.
    /// The returned snapshot owns its source and preparation provenance until explicitly released.
    /// Previously observed metadata never proves that the source remains available now.
    /// # Errors
    /// Returns `NotFound` for an absent operation, non-message intent, absent index or released source;
    /// malformed IDs and revoked account admission retain their typed boundary/SDK failures.
    pub async fn capture_attachment(
        &self,
        local_id: String,
        index: u32,
    ) -> Result<FfiOutgoingAttachment, FfiOutgoingError> {
        let local_id = parse_uuid(&local_id)?;
        let index = usize::try_from(index).map_err(|_| FfiOutgoingError::NotFound)?;
        let attachment = self.inner.capture_attachment(local_id, index).await?;
        Ok((&attachment).into())
    }

    pub async fn draft(&self, channel_id: String) -> Result<Option<FfiDraft>, FfiOutgoingError> {
        Ok(self
            .inner
            .draft(parse_uuid(&channel_id)?)
            .await?
            .map(Into::into))
    }
    pub async fn save_draft(
        &self,
        channel_id: String,
        body: FfiDraftBody,
        at_us: i64,
        expected_revision: Option<u64>,
    ) -> Result<u64, FfiOutgoingError> {
        Ok(self
            .inner
            .save_draft(
                parse_uuid(&channel_id)?,
                body.try_into()?,
                sdk::UnixMicros(at_us),
                expected_revision,
            )
            .await?)
    }
    pub async fn retry(
        &self,
        local_id: String,
        decision: FfiRetryDecision,
    ) -> Result<(), FfiOutgoingError> {
        let decision = match decision {
            FfiRetryDecision::DefiniteFailure => sdk::RetryDecision::DefiniteFailure,
            FfiRetryDecision::AcceptPossibleDuplicate => {
                sdk::RetryDecision::AcceptPossibleDuplicate
            }
        };
        Ok(self.inner.retry(parse_uuid(&local_id)?, decision).await?)
    }
    pub async fn discard(&self, local_id: String) -> Result<(), FfiOutgoingError> {
        Ok(self.inner.discard(parse_uuid(&local_id)?).await?)
    }
    pub async fn cancel_upload(&self, local_id: String) -> Result<(), FfiOutgoingError> {
        Ok(self.inner.cancel_upload(parse_uuid(&local_id)?).await?)
    }
}

#[derive(uniffi::Object)]
pub struct FfiOutgoingSubscription {
    inner: Watch<Arc<sdk::OutgoingSnapshot>>,
}

#[uniffi::export]
impl FfiOutgoingSubscription {
    pub async fn next(&self) -> Result<Option<FfiOutgoingSnapshot>, FfiError> {
        Ok(self
            .inner
            .next()
            .await?
            .map(|snapshot| snapshot.as_ref().into()))
    }
    pub fn cancel(&self) {
        self.inner.close();
    }
}
