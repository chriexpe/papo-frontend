//! Sanitized typed boundary failures; the SDK retains retry, uncertainty and authorization policy.

use papo_sdk_ui::sdk;

mod credential;
mod request;
pub use credential::{FfiCredentialError, FfiCredentialFailure};
pub use request::{FfiProblemKind, FfiRequestFailure};

/// Translation/lifecycle failures retain distinct actionable SDK causes.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    /// Foreign input failed structural or identity validation before admission.
    #[error("invalid input")]
    InvalidInput,
    /// The original client, account or resource no longer accepts work.
    #[error("capability closed")]
    Closed,
    /// Explicit cancellation ended this operation before it produced a value.
    #[error("observation cancelled")]
    Cancelled,
    /// Another operation already occupies this capability's single active request slot.
    #[error("capability already has an active request")]
    Busy,
    /// The source connection generation or capability was replaced.
    #[error("capability superseded")]
    Superseded,
    /// The requested exact identity is not available.
    #[error("identity not found")]
    NotFound,
    /// The saved account has not been freshly verified by this SDK client.
    #[error("account not verified")]
    Unverified,
    /// Normal account access has ended while its original cleanup job remains pending.
    #[error("account cleanup pending")]
    RemovalPending {
        /// Original durable job for explicit recovery or local forget.
        job_id: i64,
    },
    /// The required capability or platform service is unavailable.
    #[error("capability unavailable")]
    Unavailable,
    /// This binding cannot represent or provide the requested contract.
    #[error("unsupported contract")]
    Unsupported,
    /// Another live owner retains the requested profile.
    #[error("profile in use")]
    ProfileInUse,
    /// A blocking lifecycle operation was attempted from inside a Tokio runtime.
    #[error("lifecycle operation requires an external thread")]
    RuntimeContext,
    /// Runtime creation or an owned task failed.
    #[error("executor failed")]
    Executor,
    /// The SDK request deadline elapsed; mutation-specific APIs separately classify uncertainty.
    #[error("request timed out")]
    Timeout,
    /// A typed client, admission or account lifecycle failure.
    #[error("client failure: {reason:?}")]
    Client {
        /// Sanitized client failure category.
        reason: FfiClientFailure,
    },
    /// Durable registry/state storage failed.
    #[error("storage failure: {reason:?}")]
    Storage {
        /// Sanitized durable-storage cause.
        reason: FfiStorageFailure,
    },
    /// Credential access failed, possibly with an unsettled mutation outcome.
    #[error("credential failure: {reason:?}")]
    Credential {
        /// Exact failure-versus-uncertainty classification retained by the SDK.
        reason: FfiCredentialError,
    },
    /// The typed API request failed without exposing backend diagnostic text.
    #[error("request failure: {reason:?}")]
    Request {
        /// Sanitized transport, status or problem category.
        reason: FfiRequestFailure,
    },
}

/// Non-storage SDK client failures, including rejected authoritative resource publications.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiClientFailure {
    /// Authenticated identity did not match the original expected account.
    Identity,
    /// An authoritative response lacked required identity or pagination evidence.
    ResourceData,
    /// A whole resource replacement was rejected while its last accepted image was retained.
    ResourceRejected {
        /// Resource group that refused the replacement.
        group: crate::admission::FfiResourceGroup,
        /// Exact admission invariant that failed.
        fault: crate::admission::FfiAdmissionFault,
    },
    /// A profile request exceeded the SDK's bounded identity batch limit.
    ProfileLimit,
    /// Reconciliation exceeded its bounded event journal and needs a new generation.
    ReconcileOverflow,
    /// Resource installation requires the connection owner to reload and reconcile.
    ReconcileRequired,
    /// An in-memory history layout invariant failed without invalidating stored cache data.
    HistoryLayout,
    /// Rebuildable account cache access failed.
    Cache {
        /// Original typed cache failure.
        reason: crate::storage_errors::FfiCacheFailure,
    },
    /// Required authentication response or stored credential fields were malformed.
    InvalidAuth,
    /// Explicit sign-in is required before this operation.
    SignedOut,
    /// Worker, deadline or retry-backoff configuration was rejected.
    Configuration,
    /// The supplied server address failed canonical validation.
    Address,
    /// The SDK gateway connection failed.
    Gateway,
}

/// Durable-storage failure categories without paths, SQL or user-controlled diagnostic strings.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiStorageFailure {
    /// The profile's schema is newer than this SDK can open safely.
    NewerSchema {
        /// Stored schema version.
        found: i64,
    },
    /// A filesystem operation failed.
    Io {
        /// Sanitized OS error category.
        kind: crate::io_error::FfiIoFailure,
    },
    /// SQLite rejected the durable operation.
    Sqlite {
        /// Extended numeric SQLite code, when supplied.
        code: Option<i32>,
    },
    /// The dedicated storage worker rejected or could not complete the operation.
    Worker {
        /// Exact typed worker failure.
        reason: crate::storage_errors::FfiWorkerFailure,
    },
    /// Stored state violated the durable schema contract.
    InvalidState,
    /// The durable identity was absent.
    NotFound,
    /// A supplied registry order was incomplete, duplicated or otherwise invalid.
    InvalidOrder,
    /// The durable identity already exists.
    AlreadyExists,
}

impl From<sdk::StorageError> for FfiError {
    fn from(value: sdk::StorageError) -> Self {
        Self::from(&value)
    }
}

impl From<&sdk::StorageError> for FfiError {
    fn from(value: &sdk::StorageError) -> Self {
        use sdk::StorageError as E;
        let reason = match value {
            E::ProfileInUse => return Self::ProfileInUse,
            E::RuntimeContext => return Self::RuntimeContext,
            E::NewerSchema { found } => FfiStorageFailure::NewerSchema { found: *found },
            E::Io(error) => FfiStorageFailure::Io {
                kind: error.kind().into(),
            },
            E::Sqlite(error) => FfiStorageFailure::Sqlite {
                code: error.sqlite_error().map(|error| error.extended_code),
            },
            E::Worker(error) => FfiStorageFailure::Worker {
                reason: error.into(),
            },
            E::InvalidState => FfiStorageFailure::InvalidState,
            E::NotFound => FfiStorageFailure::NotFound,
            E::InvalidOrder => FfiStorageFailure::InvalidOrder,
            E::AlreadyExists => FfiStorageFailure::AlreadyExists,
            _ => return Self::Unsupported,
        };
        Self::Storage { reason }
    }
}

impl From<sdk::ClientError> for FfiError {
    fn from(value: sdk::ClientError) -> Self {
        Self::from(&value)
    }
}

impl From<&sdk::ClientError> for FfiError {
    fn from(value: &sdk::ClientError) -> Self {
        use sdk::ClientError as E;
        let reason = match value {
            E::ProfileInUse => return Self::ProfileInUse,
            E::RuntimeContext => return Self::RuntimeContext,
            E::Executor => return Self::Executor,
            E::Closed => return Self::Closed,
            E::Superseded => return Self::Superseded,
            E::NotFound => return Self::NotFound,
            E::Unverified => return Self::Unverified,
            E::RemovalPending { job_id } => return Self::RemovalPending { job_id: *job_id },
            E::Timeout => return Self::Timeout,
            E::Storage(error) => return error.into(),
            E::Secret(reason) => {
                return Self::Credential {
                    reason: (*reason).into(),
                };
            }
            E::Api(reason) => {
                return Self::Request {
                    reason: reason.into(),
                };
            }
            E::Identity => FfiClientFailure::Identity,
            E::ResourceData => FfiClientFailure::ResourceData,
            E::ResourceRejected(value) => FfiClientFailure::ResourceRejected {
                group: value.group.into(),
                fault: value.fault.into(),
            },
            E::ProfileLimit => FfiClientFailure::ProfileLimit,
            E::ReconcileOverflow => FfiClientFailure::ReconcileOverflow,
            E::ReconcileRequired => FfiClientFailure::ReconcileRequired,
            E::HistoryLayout => FfiClientFailure::HistoryLayout,
            E::Cache(reason) => FfiClientFailure::Cache {
                reason: reason.into(),
            },
            E::InvalidAuth => FfiClientFailure::InvalidAuth,
            E::SignedOut => FfiClientFailure::SignedOut,
            E::Configuration => FfiClientFailure::Configuration,
            E::Address(_) => FfiClientFailure::Address,
            E::Gateway(_) => FfiClientFailure::Gateway,
            _ => return Self::Unsupported,
        };
        Self::Client { reason }
    }
}
