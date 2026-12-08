//! Synchronous foreign editor captures retain original SDK payload ownership before native UI
//! disposal. SDK composer sequencing, durable admission and recovery remain the sole authority.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use papo_sdk_ui::sdk;

use crate::{
    composer::{FfiAdmissionFailure, FfiAdmissionOutcome, FfiComposer, FfiComposerError},
    error::FfiError,
    identity::parse_uuid,
    outgoing_errors::FfiOutgoingError,
    outgoing_payload::{FfiDraftBody, FfiOutgoingMessage},
};

struct Submission {
    composer: sdk::ComposerDraft,
    outgoing: sdk::OutgoingService,
    sequence: u64,
    local: sdk::Uuid,
    message: sdk::OutgoingMessage,
    at: sdk::UnixMicros,
}

/// One immutable, original-session submission with independent attachment ownership.
/// A foreign editor may dispose its tiles after capture. This capability has no durable state.
#[derive(uniffi::Object)]
pub struct FfiComposerSubmission {
    inner: Mutex<Option<Submission>>,
    started: AtomicBool,
}

#[uniffi::export]
impl FfiComposer {
    /// Retains SDK attachment/preparation ownership synchronously, before clearing native UI.
    /// # Errors
    /// Rejects malformed identities, unsupported payloads and released handles before admission.
    pub fn capture(
        &self,
        sequence: u64,
        local_id: &str,
        message: FfiOutgoingMessage,
        at_us: i64,
    ) -> Result<Arc<FfiComposerSubmission>, FfiComposerError> {
        let local = parse_uuid(local_id).map_err(FfiComposerError::before_admission)?;
        let message = message
            .try_into()
            .map_err(FfiComposerError::before_admission)?;
        Ok(Arc::new(FfiComposerSubmission {
            inner: Mutex::new(Some(Submission {
                composer: self.inner.clone(),
                outgoing: self.outgoing.clone(),
                sequence,
                local,
                message,
                at: sdk::UnixMicros(at_us),
            })),
            started: AtomicBool::new(false),
        }))
    }

    /// Retains a debounced autosave's original payload before later native edits dispose it.
    /// # Errors
    /// Rejects unsupported payloads or released attachment handles before any durable save.
    pub fn capture_save(
        &self,
        sequence: u64,
        body: FfiDraftBody,
    ) -> Result<Arc<FfiComposerSave>, FfiOutgoingError> {
        Ok(Arc::new(FfiComposerSave {
            inner: Mutex::new(Some(Save {
                composer: self.inner.clone(),
                sequence,
                body: body.try_into()?,
            })),
        }))
    }
}

#[uniffi::export]
impl FfiComposerSubmission {
    /// Starts this exact submission once. Cancellation stops waiting, never rolls back admission.
    /// # Errors
    /// Preserves definite rejection versus uncertain admission. Reusing a started ticket requires
    /// reconciliation of its original local ID and can never dispatch the payload a second time.
    pub async fn admit(&self) -> Result<(), FfiComposerError> {
        if self.started.swap(true, Ordering::AcqRel) {
            return Err(FfiComposerError::Rejected {
                disposition: FfiAdmissionFailure::Reconcile,
                reason: FfiError::Busy.into(),
            });
        }
        let (composer, sequence, local, message, at) = {
            let guard = self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let capture = guard
                .as_ref()
                .ok_or_else(|| FfiComposerError::before_admission(FfiError::Closed))?;
            (
                capture.composer.clone(),
                capture.sequence,
                capture.local,
                capture.message.clone(),
                capture.at,
            )
        };
        composer
            .send(sequence, local, message, at)
            .await
            .map_err(Into::into)
    }

    /// Settles a `Reconcile` admission, or a canceled `admit`, by this ticket's local ID: waits
    /// for any attempt still running in the SDK, then reads the outbox. `NotAdmitted` permits
    /// the same restoration as a definite rejection; `Admitted` hands recovery to the outbox.
    /// # Errors
    /// Returns Closed after release or session closure, or a storage failure. Neither proves an
    /// outcome: keep the ticket and do not restore.
    pub async fn reconcile(&self) -> Result<FfiAdmissionOutcome, FfiOutgoingError> {
        let (outgoing, local) = {
            let guard = self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let capture = guard.as_ref().ok_or(FfiError::Closed)?;
            (capture.outgoing.clone(), capture.local)
        };
        Ok(outgoing.reconcile_admission(local).await?.into())
    }

    /// Fresh independent foreign wrappers for restoration after a definite rejection.
    /// Native code combines this payload with its original text-selection/IME value. An uncertain
    /// admission must first be reconciled in the outbox; a snapshot is not permission to resend.
    /// # Errors
    /// Returns Closed after this ticket's explicit release.
    pub fn snapshot(&self) -> Result<FfiOutgoingMessage, FfiError> {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let capture = guard.as_ref().ok_or(FfiError::Closed)?;
        Ok((&capture.message).into())
    }

    /// Drops this ticket's pin. An already-started SDK admission retains its own ownership.
    pub fn release(&self) {
        let capture = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(capture);
    }
}

struct Save {
    composer: sdk::ComposerDraft,
    sequence: u64,
    body: sdk::DraftBody,
}

/// A debounced autosave with SDK-owned immutable bytes and original composer sequencing.
#[derive(uniffi::Object)]
pub struct FfiComposerSave {
    inner: Mutex<Option<Save>>,
}

#[uniffi::export]
impl FfiComposerSave {
    /// Saves this capture once; a superseded sequence remains an SDK no-op.
    /// # Errors
    /// Returns Closed after release or use, and preserves SDK draft, storage and session failures.
    pub async fn save(&self, at_us: i64) -> Result<(), FfiOutgoingError> {
        let capture = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .ok_or(FfiError::Closed)?;
        Ok(capture
            .composer
            .save(capture.sequence, capture.body, sdk::UnixMicros(at_us))
            .await?)
    }

    /// Drops an abandoned debounce capture; it never submits or clears a durable draft.
    pub fn release(&self) {
        let capture = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(capture);
    }
}
