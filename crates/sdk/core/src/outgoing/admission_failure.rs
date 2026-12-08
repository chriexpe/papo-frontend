//! Whether a failed durable admission proves absence; uncertainty never authorizes a retry.

use super::OutgoingError;

/// Evidence available after `enqueue` or `ComposerDraft::send` returns an error.
/// This describes admission only, never HTTP delivery of a committed operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AdmissionFailure {
    /// Validation, stale draft or budget rejection occurred before a successful commit.
    /// The host may restore the submitted editor contents while preserving newer edits.
    NotAdmitted,
    /// Inspect the same local operation identity before restoring or resubmitting.
    /// A canceled waiter also belongs here, even though it produces no `OutgoingError`.
    Reconcile,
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
