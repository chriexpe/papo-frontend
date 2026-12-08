//! Credential failure translation; generation allocation and uncertain-write recovery stay in the SDK.

use papo_sdk_ui::sdk;

/// Sanitized result of a platform credential operation or its read-back fence.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCredentialFailure {
    /// The SDK deadline elapsed before a definite platform answer.
    Timeout,
    /// The waiting SDK operation was cancelled.
    Canceled,
    /// The platform secure store was unavailable.
    Unavailable,
    /// Platform policy or user-account permissions denied access.
    AccessDenied,
    /// The platform operation failed without a more specific sanitized category.
    Failed,
    /// A read did not establish that all earlier mutations of the exact key had settled.
    Unfenced,
}

/// Credential admission and outcome classification retained by the SDK credential owner.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCredentialError {
    /// The operation failed with a definite classified result.
    Failure {
        /// Sanitized platform or SDK deadline/cancellation cause.
        reason: FfiCredentialFailure,
    },
    /// A write/delete may still complete; fenced read-back is required before reuse.
    Uncertain {
        /// Cause that prevented the SDK from proving the mutation's outcome.
        reason: FfiCredentialFailure,
    },
    /// A newer durable credential generation replaced this request.
    Superseded,
    /// Another credential operation owns the key's admission slot.
    Busy,
    /// No registered current credential owner exists for the account.
    UnknownAccount,
    /// The SDK credential boundary cannot safely admit more work on this entry.
    Poisoned,
    /// The SDK supplied a classification this binding does not yet represent.
    Unsupported,
}

impl From<sdk::secret::SecretFailure> for FfiCredentialFailure {
    fn from(value: sdk::secret::SecretFailure) -> Self {
        use sdk::secret::{SecretFailure as E, SecretStoreError as S};
        match value {
            E::Timeout => Self::Timeout,
            E::Canceled => Self::Canceled,
            E::Unfenced => Self::Unfenced,
            E::Store(S::Unavailable) => Self::Unavailable,
            E::Store(S::AccessDenied) => Self::AccessDenied,
            _ => Self::Failed,
        }
    }
}

impl From<sdk::secret::SecretError> for FfiCredentialError {
    fn from(value: sdk::secret::SecretError) -> Self {
        use sdk::secret::SecretError as E;
        match value {
            E::Failure(reason) => Self::Failure {
                reason: reason.into(),
            },
            E::Uncertain(reason) => Self::Uncertain {
                reason: reason.into(),
            },
            E::Superseded => Self::Superseded,
            E::Busy => Self::Busy,
            E::UnknownAccount => Self::UnknownAccount,
            E::Poisoned => Self::Poisoned,
            _ => Self::Unsupported,
        }
    }
}
