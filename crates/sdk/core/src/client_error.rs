//! Typed client lifecycle failures; transport and storage retain their own error categories.

use crate::{ServerAddressError, StorageError, secret::SecretError};

/// SDK failures contain no credentials, addresses, server text or message contents.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ClientError {
    /// Another owner holds this profile; no session was started.
    #[error("profile already in use")]
    ProfileInUse,
    /// A lifecycle call requiring an external thread ran inside Tokio.
    #[error("client lifecycle requires an external thread")]
    RuntimeContext,
    /// Runtime creation or an owned task failed.
    #[error("client executor failed")]
    Executor,
    /// Work admission has ended.
    #[error("client or session closed")]
    Closed,
    /// A newer generation replaced this operation; its result was discarded.
    #[error("session generation superseded")]
    Superseded,
    /// The requested identity is unavailable.
    #[error("identity not found")]
    NotFound,
    /// The saved account has no freshly verified identity in this client.
    #[error("account identity has not been verified")]
    Unverified,
    /// Local account access is revoked while its approved cleanup/forget policy remains pending.
    #[error("account cleanup pending")]
    RemovalPending {
        /// Original durable removal/sign-out job, used for explicit recovery or local forget.
        job_id: i64,
    },
    /// Authenticated identity did not match the expected account.
    #[error("account identity mismatch")]
    Identity,
    /// An authoritative resource lacked a required identity or pagination boundary.
    #[error("invalid resource response")]
    ResourceData,
    /// An authoritative resource replacement failed admission. The group kept its last
    /// admitted value; this is a wire fault and never invalidates cached data.
    #[error(transparent)]
    ResourceRejected(#[from] crate::ResourceRejection),
    /// A profile request exceeded the bounded 1000-ID admission limit.
    #[error("profile request limit exceeded")]
    ProfileLimit,
    /// Reconcile could not keep up with the bounded event journal; a new generation is required.
    #[error("reconcile event journal overflow")]
    ReconcileOverflow,
    /// Resource installation could not finish; the connection driver must reload and reconcile.
    #[error("resource reconciliation required")]
    ReconcileRequired,
    /// A history layout broke an SDK invariant before anything was written. Distinct from
    /// `Cache`: stored data is intact, so this never invalidates the account cache.
    #[error("history layout invariant violated")]
    HistoryLayout,
    /// Rebuildable account storage failed.
    #[error(transparent)]
    Cache(#[from] crate::CacheError),
    /// Required typed response fields or saved credentials were malformed.
    #[error("invalid authentication response")]
    InvalidAuth,
    /// The caller must sign in before this operation.
    #[error("account signed out")]
    SignedOut,
    /// The request deadline expired; authentication mutations may have reached the server.
    #[error("request timed out")]
    Timeout,
    /// Invalid worker, deadline or backoff configuration.
    #[error("invalid client configuration")]
    Configuration,
    /// Input address failed canonical validation.
    #[error(transparent)]
    Address(#[from] ServerAddressError),
    /// Durable storage failed.
    #[error(transparent)]
    Storage(StorageError),
    /// Credential access failed, possibly with an uncertain mutation outcome.
    #[error(transparent)]
    Secret(#[from] SecretError),
    /// A typed transport failure; its diagnostic formatting is sanitized.
    #[error(transparent)]
    Api(#[from] papo_api::Error),
    /// A sanitized single-socket gateway failure.
    #[error(transparent)]
    Gateway(#[from] papo_api::gateway::Error),
}

impl From<StorageError> for ClientError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::ProfileInUse => Self::ProfileInUse,
            StorageError::RuntimeContext => Self::RuntimeContext,
            error => Self::Storage(error),
        }
    }
}

impl ClientError {
    /// Classifies a mutation only after its dispatch boundary was entered. A connection
    /// refusal is definite; timeout, undecodable acknowledgment and server failures are not.
    pub(crate) fn mutation_outcome_unknown(&self) -> bool {
        match self {
            Self::Api(papo_api::Error::NotDispatched) => false,
            Self::Api(
                papo_api::Error::Problem { status, .. } | papo_api::Error::Http { status },
            ) => *status >= 500 || *status == 408,
            _ => true,
        }
    }
}
