//! One SDK composer capability per native editor; selection, IME and visible clearing remain Kotlin state.

use crate::{
    error::FfiError,
    identity::parse_uuid,
    outgoing_errors::FfiOutgoingError,
    outgoing_payload::{FfiDraft, FfiDraftBody, FfiOutgoingMessage},
    session::FfiSession,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// One original-session SDK draft sequencer, retained independently of native editor state.
#[derive(uniffi::Object)]
pub struct FfiComposer {
    pub(crate) inner: sdk::ComposerDraft,
    /// The same session's outbox, which settles uncertain admissions by local identity.
    pub(crate) outgoing: sdk::OutgoingService,
}

#[uniffi::export]
impl FfiSession {
    /// Opens an editor capability for this session and channel; no draft is read or written yet.
    /// # Errors
    /// Returns `Closed` for a revoked session or `InvalidInput` for a malformed channel UUID.
    pub fn composer(&self, channel_id: &str) -> Result<Arc<FfiComposer>, FfiError> {
        self.ensure_open()?;
        let outgoing = self.inner.outgoing();
        Ok(Arc::new(FfiComposer {
            inner: outgoing.composer(parse_uuid(channel_id)?),
            outgoing,
        }))
    }
}

#[uniffi::export]
impl FfiComposer {
    /// Whether the original SDK composer can no longer admit draft work.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.inner.is_closed()
    }
    /// Reads the current durable draft with independent SDK ownership of its local sources.
    /// # Errors
    /// Preserves SDK session, storage, and draft decoding failures.
    pub async fn load(&self) -> Result<Option<FfiDraft>, FfiOutgoingError> {
        Ok(self.inner.load().await?.map(Into::into))
    }
    /// Saves this editor sequence with a timestamp in Unix microseconds.
    /// Superseded sequences are successful no-ops. Applied saves acknowledge after a FULL commit.
    /// # Errors
    /// Rejects invalid or released payload sources and preserves SDK storage/session failures.
    pub async fn save(
        &self,
        sequence: u64,
        body: FfiDraftBody,
        at_us: i64,
    ) -> Result<(), FfiOutgoingError> {
        Ok(self
            .inner
            .save(sequence, body.try_into()?, sdk::UnixMicros(at_us))
            .await?)
    }
    /// One FULL composer-to-outbox transfer. Cancellation stops waiting; it cannot prove
    /// admission failed. Reconcile `local_id` before restoring or submitting the same payload.
    /// # Errors
    /// Returns the exact typed cause plus definite rejection or uncertain admission evidence.
    pub async fn send(
        &self,
        sequence: u64,
        local_id: String,
        message: FfiOutgoingMessage,
        at_us: i64,
    ) -> Result<(), FfiComposerError> {
        let local = parse_uuid(&local_id).map_err(FfiComposerError::before_admission)?;
        let message = message
            .try_into()
            .map_err(FfiComposerError::before_admission)?;
        self.inner
            .send(sequence, local, message, sdk::UnixMicros(at_us))
            .await
            .map_err(Into::into)
    }
}

/// What the outbox holds for a local identity once every attempt to admit it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAdmissionOutcome {
    /// The operation is in the outbox; its recovery belongs there. Never restore or resubmit.
    Admitted,
    /// No attempt entered the outbox and none is running; the editor may restore its payload.
    NotAdmitted,
}
impl From<sdk::AdmissionOutcome> for FfiAdmissionOutcome {
    fn from(value: sdk::AdmissionOutcome) -> Self {
        match value {
            sdk::AdmissionOutcome::NotAdmitted => Self::NotAdmitted,
            // A future outcome is treated as admitted: it never licenses a restore.
            _ => Self::Admitted,
        }
    }
}

/// The SDK's evidence after a failed durable admission; never a retry instruction.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiAdmissionFailure {
    /// The SDK proved that this attempt did not durably enter the outbox.
    NotAdmitted,
    /// The attempt may have been admitted; inspect its original local ID before any retry.
    Reconcile,
}
/// Failed composer transfer with explicit admission evidence separate from its typed cause.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiComposerError {
    /// The transfer returned a failure; its disposition determines whether reconciliation is needed.
    #[error("composer admission failed")]
    Rejected {
        /// SDK evidence about durable admission, never an automatic retry instruction.
        disposition: FfiAdmissionFailure,
        /// Original validation, lifecycle, source or storage failure.
        reason: FfiOutgoingError,
    },
}
impl FfiComposerError {
    pub(crate) fn before_admission(cause: FfiError) -> Self {
        Self::Rejected {
            disposition: FfiAdmissionFailure::NotAdmitted,
            reason: cause.into(),
        }
    }
}
impl From<sdk::OutgoingError> for FfiComposerError {
    fn from(reason: sdk::OutgoingError) -> Self {
        let disposition = match reason.admission_failure() {
            sdk::AdmissionFailure::NotAdmitted => FfiAdmissionFailure::NotAdmitted,
            _ => FfiAdmissionFailure::Reconcile,
        };
        Self::Rejected {
            disposition,
            reason: reason.into(),
        }
    }
}
