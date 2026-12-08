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

#[derive(uniffi::Object)]
pub struct FfiComposer {
    pub(crate) inner: sdk::ComposerDraft,
}

#[uniffi::export]
impl FfiSession {
    pub fn composer(&self, channel_id: String) -> Result<Arc<FfiComposer>, FfiError> {
        self.ensure_open()?;
        Ok(Arc::new(FfiComposer {
            inner: self.inner.outgoing().composer(parse_uuid(&channel_id)?),
        }))
    }
}

#[uniffi::export]
impl FfiComposer {
    pub fn is_closed(&self) -> bool {
        self.inner.is_closed()
    }
    pub async fn load(&self) -> Result<Option<FfiDraft>, FfiOutgoingError> {
        Ok(self.inner.load().await?.map(Into::into))
    }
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
    /// admission failed. Reconcile local_id before restoring or submitting the same payload.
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

/// The SDK's evidence after a failed durable admission; never a retry instruction.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiAdmissionFailure {
    NotAdmitted,
    Reconcile,
}
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiComposerError {
    #[error("composer admission failed")]
    Rejected {
        disposition: FfiAdmissionFailure,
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
