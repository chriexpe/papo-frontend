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

/// Explicit user decision for retrying a retained outgoing operation.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiRetryDecision {
    /// Retry only an operation whose failure proves it was not accepted by the backend.
    DefiniteFailure,
    /// The user accepts a possible duplicate after inspecting an unknown prior outcome.
    AcceptPossibleDuplicate,
}

/// Original account's durable outbox and draft service; this object adds no queue or retry policy.
#[derive(uniffi::Object)]
pub struct FfiOutgoing {
    pub(crate) inner: sdk::OutgoingService,
}

#[uniffi::export]
impl FfiSession {
    /// Retains this exact account incarnation's outgoing service.
    #[must_use]
    pub fn outgoing(&self) -> Arc<FfiOutgoing> {
        Arc::new(FfiOutgoing {
            inner: self.inner.outgoing(),
        })
    }
}

#[uniffi::export]
impl FfiOutgoing {
    /// Dropping the waiter is not a rollback. After an error or a dropped waiter, settle the same
    /// local ID with [`Self::reconcile_admission`] before restoring or resubmitting anything.
    /// # Errors
    /// Returns typed payload, identity, lifecycle, budget or durable admission failures.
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
    /// Exact-draft admission retains the captured draft until Sent. Interactive editors use `FfiComposer`.
    /// An error or dropped waiter is settled with [`Self::reconcile_admission`] for the same local ID.
    /// # Errors
    /// Returns malformed identity, stale draft revision or the SDK's typed admission failure.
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
    /// Settles whether `local_id` entered this account's outbox: waits for any attempt still
    /// running in the SDK, then reads the outbox. `Admitted` hands recovery to the outbox;
    /// `NotAdmitted` permits restoring the payload. Never a retry instruction.
    /// # Errors
    /// Returns invalid input for a malformed ID, or a closed-session/storage failure that proves
    /// neither outcome: do not restore.
    pub async fn reconcile_admission(
        &self,
        local_id: String,
    ) -> Result<crate::composer::FfiAdmissionOutcome, FfiOutgoingError> {
        Ok(self
            .inner
            .reconcile_admission(parse_uuid(&local_id)?)
            .await?
            .into())
    }
    /// Observes the initial committed outbox image and coalesced subsequent images.
    /// Prefer the incremental outgoing list for a mounted list with frequent progress updates.
    /// # Errors
    /// Returns the SDK's account or durable outbox initialization failure.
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

    /// Loads a durable channel draft with independent source pins for its captured attachments.
    /// # Errors
    /// Returns malformed identity, account closure or a typed durable/source failure.
    pub async fn draft(&self, channel_id: String) -> Result<Option<FfiDraft>, FfiOutgoingError> {
        Ok(self
            .inner
            .draft(parse_uuid(&channel_id)?)
            .await?
            .map(Into::into))
    }
    /// Commits a draft and returns its new revision; an empty body clears its durable content.
    /// A supplied revision fences another editor, while none explicitly replaces the current draft.
    /// # Errors
    /// Returns invalid input, stale revision, attachment, account or durable storage failures.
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
    /// Requests an explicitly permitted retry of this original local operation.
    /// # Errors
    /// Returns missing identity, incompatible operation state, closure or durable failures.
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
    /// Discards an eligible retained operation through the SDK's existing dependency rules.
    /// # Errors
    /// Returns missing identity, incompatible state, closure or durable failures.
    pub async fn discard(&self, local_id: String) -> Result<(), FfiOutgoingError> {
        Ok(self.inner.discard(parse_uuid(&local_id)?).await?)
    }
    /// Cancels attachment upload without inferring whether the server accepted the request.
    /// # Errors
    /// Returns missing identity, incompatible state, closure or durable failures.
    pub async fn cancel_upload(&self, local_id: String) -> Result<(), FfiOutgoingError> {
        Ok(self.inner.cancel_upload(parse_uuid(&local_id)?).await?)
    }
}

/// Cancellable coalescing observer; it retains no independent durable outbox state.
#[derive(uniffi::Object)]
pub struct FfiOutgoingSubscription {
    inner: Watch<Arc<sdk::OutgoingSnapshot>>,
}

#[uniffi::export]
impl FfiOutgoingSubscription {
    /// Returns the next SDK image, or none after cancellation or source closure.
    /// # Errors
    /// Returns Busy when another next call is already pending on this observer.
    pub async fn next(&self) -> Result<Option<FfiOutgoingSnapshot>, FfiError> {
        Ok(self
            .inner
            .next()
            .await?
            .map(|snapshot| snapshot.as_ref().into()))
    }
    /// Releases the SDK observation even when an earlier foreign await remains parked.
    pub fn cancel(&self) {
        self.inner.close();
    }
}
