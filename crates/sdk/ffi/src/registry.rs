//! Saved identity and recoverable removal translation; SDK UI owns observable registry lists.

use crate::identity::FfiAccountId;
use crate::removal::{FfiPushCleanupFailure, FfiPushCleanupStatus, FfiRemovalMode};
use papo_sdk_ui::sdk;

/// Non-secret saved server identity in the SDK's durable display order.
#[derive(Clone, uniffi::Record)]
pub struct FfiSavedServer {
    /// Frozen versioned server identifier derived by the SDK from the canonical address.
    pub id: String,
    /// Canonical saved address, for presentation/navigation rather than diagnostic logging.
    pub address: String,
    /// Local registry insertion time in Unix microseconds.
    pub added_at_us: i64,
}

/// Public saved-account metadata; it is not a verified session or credential authority.
#[derive(Clone, uniffi::Record)]
pub struct FfiSavedAccount {
    /// Account identity including both server and backend user.
    pub id: FfiAccountId,
    /// Last verified backend username.
    pub username: String,
    /// Last known display-name override.
    pub display_name: Option<String>,
    /// Last known SDK avatar reference, if any.
    pub avatar_ref: Option<String>,
    /// Whether this is the server's explicitly selected account.
    pub active: bool,
    /// Local account creation time in Unix microseconds.
    pub created_at_us: i64,
}

/// The hidden registry identity owned by a persisted cleanup job.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiRemovalTarget {
    /// Cleanup of one account, leaving its saved server in place.
    Account {
        /// Exact account being removed.
        account: FfiAccountId,
    },
    /// Final server cleanup after its account jobs.
    Server {
        /// SDK server identity being removed.
        server_id: String,
    },
    /// The SDK supplied a target this binding does not yet represent.
    Unsupported,
}

/// Next unacknowledged idempotent cleanup step, retained across process restarts.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiRemovalStep {
    /// Revoke session capabilities and close their account connections.
    StopSession,
    /// Delete generation-qualified platform credentials with read-back fencing.
    Secrets,
    /// Delete account cache files and sidecars.
    Cache,
    /// Delete only this account's shared-media references.
    MediaRefs,
    /// Delete account-owned durable rows.
    StateRows,
    /// Remove the hidden registry identity and completed cleanup job atomically.
    Finalize,
    /// Local private cleanup is complete; remote recovery retains only restricted credentials.
    RemotePush,
    /// The SDK supplied a step this binding does not yet represent.
    Unsupported,
}

/// Sanitized failure retained until its cleanup step succeeds.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiRemovalFailure {
    /// Session resource cleanup has not completed.
    SessionStop,
    /// Credential read-back reached its deadline.
    SecretTimeout,
    /// Cancellation interrupted the cleanup step.
    Canceled,
    /// The credential provider reported a definite failure.
    SecretStore,
    /// Fenced read-back has not established the credential mutation outcome.
    SecretUncertain,
    /// Credential generation or concurrent-use admission was rejected.
    CredentialState,
    /// Deleting an account cache or sidecar failed.
    CacheIo,
    /// Removing account-owned media references failed.
    MediaRefs,
    /// A filesystem task did not complete normally.
    FileTask,
    /// The SDK supplied a failure this binding does not yet represent.
    Unsupported,
}

/// Durable removal progress; cleanup failure never makes a hidden account usable again.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiRemovalJob {
    /// Durable monotonically allocated job identifier.
    pub id: i64,
    /// Original account or server being removed.
    pub target: FfiRemovalTarget,
    /// Next unacknowledged step.
    pub step: FfiRemovalStep,
    /// Last failure, cleared only after a successful retry.
    pub failure: Option<FfiRemovalFailure>,
    /// Permanent removal or sign-out's existing saved-account/cache policy.
    pub mode: FfiRemovalMode,
    /// Actual remote push cleanup evidence, independent of local progress.
    pub push: FfiPushCleanupStatus,
    /// Last sanitized remote refusal, if any.
    pub push_failure: Option<FfiPushCleanupFailure>,
}

impl From<&sdk::SavedServer> for FfiSavedServer {
    fn from(value: &sdk::SavedServer) -> Self {
        Self {
            id: value.address.id().to_string(),
            address: value.address.as_str().to_owned(),
            added_at_us: value.added_at.0,
        }
    }
}

impl From<&sdk::SavedAccount> for FfiSavedAccount {
    fn from(value: &sdk::SavedAccount) -> Self {
        Self {
            id: value.id.into(),
            username: value.username.clone(),
            display_name: value.display_name.clone(),
            avatar_ref: value.avatar_ref.clone(),
            active: value.active,
            created_at_us: value.created_at.0,
        }
    }
}

impl From<&sdk::removal::RemovalJob> for FfiRemovalJob {
    fn from(value: &sdk::removal::RemovalJob) -> Self {
        use sdk::removal::{RemovalFailureKind as F, RemovalStep as S, RemovalTarget as T};
        Self {
            id: value.id,
            target: match value.target {
                T::Account(account) => FfiRemovalTarget::Account {
                    account: account.into(),
                },
                T::Server(server) => FfiRemovalTarget::Server {
                    server_id: server.to_string(),
                },
                _ => FfiRemovalTarget::Unsupported,
            },
            step: match value.step {
                S::StopSession => FfiRemovalStep::StopSession,
                S::Secrets => FfiRemovalStep::Secrets,
                S::Cache => FfiRemovalStep::Cache,
                S::MediaRefs => FfiRemovalStep::MediaRefs,
                S::StateRows => FfiRemovalStep::StateRows,
                S::Finalize => FfiRemovalStep::Finalize,
                S::RemotePush => FfiRemovalStep::RemotePush,
                _ => FfiRemovalStep::Unsupported,
            },
            failure: value.failure.map(|reason| match reason {
                F::SessionStop => FfiRemovalFailure::SessionStop,
                F::SecretTimeout => FfiRemovalFailure::SecretTimeout,
                F::Canceled => FfiRemovalFailure::Canceled,
                F::SecretStore => FfiRemovalFailure::SecretStore,
                F::SecretUncertain => FfiRemovalFailure::SecretUncertain,
                F::CredentialState => FfiRemovalFailure::CredentialState,
                F::CacheIo => FfiRemovalFailure::CacheIo,
                F::MediaRefs => FfiRemovalFailure::MediaRefs,
                F::FileTask => FfiRemovalFailure::FileTask,
                _ => FfiRemovalFailure::Unsupported,
            }),
            mode: value.mode.into(),
            push: value.push.into(),
            push_failure: value.push_failure.map(Into::into),
        }
    }
}
