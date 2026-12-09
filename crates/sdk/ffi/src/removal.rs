//! Typed remote-cleanup evidence and explicit recovery actions. The SDK owns all journal,
//! credential retention, ambiguity and token-fence policy; no push activation occurs here.

use crate::{client::FfiClient, error::FfiError};
use papo_sdk_ui::sdk;

/// Evidence for the original account's remote registration, not provider delivery cancellation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPushCleanupStatus {
    /// No active registration is durably tracked; historical remote absence is unproven.
    NoTrackedRegistration,
    /// Cleanup has not been dispatched or was definitely refused.
    Pending,
    /// An admitted write's completion is unestablished; it is never automatically replayed.
    Unknown,
    /// The original cleanup was acknowledged as removed or owner-scoped absent.
    Removed,
    /// The user explicitly abandoned remote recovery; this does not assert remote erasure.
    LocallyForgotten,
    /// A future SDK status this binding does not interpret as success.
    Unsupported,
}

impl From<sdk::removal::PushCleanupStatus> for FfiPushCleanupStatus {
    fn from(value: sdk::removal::PushCleanupStatus) -> Self {
        use sdk::removal::PushCleanupStatus as S;
        match value {
            S::NoTrackedRegistration => Self::NoTrackedRegistration,
            S::Pending => Self::Pending,
            S::Unknown => Self::Unknown,
            S::Removed => Self::Removed,
            S::LocallyForgotten => Self::LocallyForgotten,
            _ => Self::Unsupported,
        }
    }
}

/// Persisted cleanup reason without a token, address or backend diagnostic message.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiPushCleanupFailure {
    /// No origin mutation bytes were sent.
    NotDispatched,
    /// Cleanup could not establish authenticated identity.
    Authentication,
    /// Protected credential access failed or remained Uncertain.
    Credential,
    /// The backend definitely rejected the attempted operation.
    Rejected {
        /// Actual HTTP response status.
        status: u16,
    },
    /// No usable completion was established before interruption or timeout.
    Unavailable,
    /// Protected recovery material did not match the captured registration.
    InvalidRecovery,
    /// A future cause which is not interpreted as a completed cleanup.
    Unsupported,
}

impl From<sdk::removal::PushCleanupFailure> for FfiPushCleanupFailure {
    fn from(value: sdk::removal::PushCleanupFailure) -> Self {
        use sdk::removal::PushCleanupFailure as F;
        match value {
            F::NotDispatched => Self::NotDispatched,
            F::Authentication => Self::Authentication,
            F::Credential => Self::Credential,
            F::Rejected { status } => Self::Rejected { status },
            F::Unavailable => Self::Unavailable,
            F::InvalidRecovery => Self::InvalidRecovery,
            _ => Self::Unsupported,
        }
    }
}

/// Local data policy captured when the job was admitted.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiRemovalMode {
    /// Remove the saved account and its private durable data.
    Permanent,
    /// Sign out while keeping the existing saved-account/cache semantics.
    SignOut,
    /// A future SDK mode this binding does not interpret.
    Unsupported,
}

impl From<sdk::removal::RemovalMode> for FfiRemovalMode {
    fn from(value: sdk::removal::RemovalMode) -> Self {
        match value {
            sdk::removal::RemovalMode::Permanent => Self::Permanent,
            sdk::removal::RemovalMode::SignOut => Self::SignOut,
            _ => Self::Unsupported,
        }
    }
}

#[uniffi::export]
impl FfiClient {
    /// Makes one explicit cleanup attempt for the original account job. An older Unknown
    /// keeps its token fence even when this later attempt is acknowledged.
    /// # Errors
    /// Returns missing job, unfinished local cleanup, storage/credential or logout failures.
    pub async fn retry_push_cleanup(&self, job_id: i64) -> Result<FfiPushCleanupStatus, FfiError> {
        Ok(self.handle.retry_push_cleanup(job_id).await?.into())
    }

    /// Explicitly forgets locally without claiming remote erasure. Fenced secret deletion and
    /// private-data cleanup stay SDK-owned; unresolved token fingerprints remain safety fences.
    /// # Errors
    /// Returns a missing job or durable failure. Pending platform erasure remains observable.
    pub async fn forget_removal_locally(&self, job_id: i64) -> Result<(), FfiError> {
        Ok(self.handle.forget_removal_locally(job_id).await?)
    }
}
