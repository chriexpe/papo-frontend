//! Whether a failed durable admission proves absence, and settling it by local identity when it
//! does not; uncertainty never authorizes a retry. The outbox rows and the FULL writer that
//! admits them stay the only evidence: this module waits for attempts and reads, nothing else.

use super::{OutgoingError, OutgoingService};
use crate::{ClientError, Session, Uuid};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use tokio::sync::Notify;

/// Evidence available after `enqueue` or `ComposerDraft::send` returns an error.
/// This describes admission only, never HTTP delivery of a committed operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AdmissionFailure {
    /// Validation, stale draft or budget rejection occurred before this call could commit.
    /// The host may restore the submitted editor contents while preserving newer edits. This
    /// speaks for this call only: a repeated submission of an identity whose earlier attempt
    /// was uncertain proves nothing about that attempt; settle it with `reconcile_admission`.
    NotAdmitted,
    /// Inspect the same local operation identity before restoring or resubmitting:
    /// [`OutgoingService::reconcile_admission`]. A canceled waiter also belongs here, even
    /// though it produces no `OutgoingError`.
    Reconcile,
}

/// What the durable outbox holds for one local identity once every attempt to admit it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AdmissionOutcome {
    /// The operation entered this account's outbox, whatever its state now (Queued through
    /// Sent, Failed, Unknown or discarded and not yet compacted). It speaks for the identity,
    /// not for any particular payload. Its recovery belongs to the outbox: never restore or
    /// resubmit the payload.
    Admitted,
    /// No attempt with this identity entered this account's outbox and none is still running.
    /// The host may restore the submitted contents, preserving newer edits.
    NotAdmitted,
}

impl OutgoingService {
    /// Settles [`AdmissionFailure::Reconcile`] for `local`. Waits until this account's attempts
    /// to admit `local` have ended, including one whose caller stopped waiting, then reads the
    /// outbox through the writer behind any commit they queued. Works while signed out. Settle
    /// promptly: Sent rows stay for the account's newest 256 sends, but a row the user
    /// discarded is compacted at the next confirmed send, after which it reads `NotAdmitted`.
    /// # Errors
    /// Returns `Session(Closed)` once the session or client closed, or a storage failure.
    /// Neither proves an outcome: the host must not restore the payload.
    pub async fn reconcile_admission(
        &self,
        local: Uuid,
    ) -> Result<AdmissionOutcome, OutgoingError> {
        if self.session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move {
                session.inner.outgoing.admissions.settled(local).await;
                Ok(session
                    .client
                    .inner
                    .registry
                    .outgoing_admitted(session.account(), local)
                    .await)
            })
            .await?
            .map(|admitted| {
                if admitted {
                    AdmissionOutcome::Admitted
                } else {
                    AdmissionOutcome::NotAdmitted
                }
            })
    }
}

/// Admission attempts still running, per local identity, in one account's queue.
#[derive(Default)]
pub(super) struct Admissions {
    running: Mutex<HashMap<Uuid, usize>>,
    ended: Notify,
}

impl Admissions {
    /// Returns once no attempt to admit `local` is running.
    async fn settled(&self, local: Uuid) {
        loop {
            let ended = self.ended.notified();
            tokio::pin!(ended);
            // Registered before the check, so an attempt ending in between still wakes us.
            ended.as_mut().enable();
            if !self.lock().contains_key(&local) {
                return;
            }
            ended.await;
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, usize>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One running attempt to admit a local identity. Begun in the caller's first poll, before the
/// work is handed to the SDK runtime, and moved into that work: it ends when the work ends,
/// even if the caller stopped waiting, or when the work is dropped without running.
pub(super) struct AdmissionAttempt {
    session: Session,
    local: Uuid,
}

impl AdmissionAttempt {
    pub(super) fn begin(session: &Session, local: Uuid) -> Self {
        *session
            .inner
            .outgoing
            .admissions
            .lock()
            .entry(local)
            .or_default() += 1;
        Self {
            session: session.clone(),
            local,
        }
    }
}

impl Drop for AdmissionAttempt {
    fn drop(&mut self) {
        let admissions = &self.session.inner.outgoing.admissions;
        {
            let mut running = admissions.lock();
            if let Some(count) = running.get_mut(&self.local) {
                *count -= 1;
                if *count == 0 {
                    running.remove(&self.local);
                }
            }
        }
        admissions.ended.notify_waiters();
    }
}

impl OutgoingError {
    /// Classifies only failed durable admission (`enqueue`/composer `send`). A duplicate local
    /// ID, dispatch failure, storage cutoff or canceled waiter does not establish absence.
    /// Use the existing outbox to reconcile; this is never an automatic retry instruction.
    #[must_use]
    pub fn admission_failure(&self) -> AdmissionFailure {
        match self {
            Self::InvalidInput | Self::StaleDraft | Self::Budget => AdmissionFailure::NotAdmitted,
            _ => AdmissionFailure::Reconcile,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_dispatch_and_duplicate_id_never_restore_automatically() {
        for failure in [
            OutgoingError::AlreadyExists,
            OutgoingError::Session(crate::ClientError::Closed),
            OutgoingError::Session(crate::ClientError::Executor),
            OutgoingError::Storage(crate::StorageError::Worker(
                crate::storage_worker::WorkerError::ShutdownDeadline,
            )),
        ] {
            assert_eq!(failure.admission_failure(), AdmissionFailure::Reconcile);
        }
        assert_eq!(
            OutgoingError::StaleDraft.admission_failure(),
            AdmissionFailure::NotAdmitted
        );
        assert_eq!(
            OutgoingError::Budget.admission_failure(),
            AdmissionFailure::NotAdmitted
        );
    }
}
