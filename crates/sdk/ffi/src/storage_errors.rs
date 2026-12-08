//! Sanitized durable-worker and disposable-cache causes, including shutdown uncertainty.

use papo_sdk_ui::sdk;

/// Storage-worker cause without SQL, paths, row contents or parameters.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiWorkerFailure {
    /// Shutdown began before this command could be admitted.
    AdmissionClosed,
    /// The database is closing or was already closed, including after an earlier failure.
    DatabaseClosed,
    /// SQLite rejected the operation; only its numeric extended result code is retained.
    Sqlite {
        /// Extended engine result code, when one was supplied.
        code: Option<i32>,
    },
    /// Schema/identity initialization failed without a narrower category.
    Initialization,
    /// The file's schema is newer than this SDK can open.
    NewerSchema {
        /// Schema version found in the existing file.
        found: u32,
        /// Highest version understood by this SDK.
        supported: u32,
    },
    /// SQLite's integrity check did not succeed.
    IntegrityCheckFailed,
    /// A bounded transaction exceeded its affected-row allowance.
    RowLimit,
    /// SQL execution exhausted its per-turn time allowance.
    TurnDeadline,
    /// An admitted write lacked persistence acknowledgement at the shutdown deadline.
    ShutdownDeadline,
    /// A trusted atomic state transaction returned its own rejection.
    TransactionRejected,
    /// A storage callback panicked, causing its database to close.
    CallbackPanicked,
    /// The worker ended without a commit result.
    WorkerStopped,
    /// A blocking lifecycle/join operation was called inside a Tokio runtime.
    RuntimeContext,
    /// Worker capacity or timing configuration was invalid.
    InvalidConfiguration,
    /// The same database path was already registered on this worker.
    AlreadyRegistered,
    /// Thread creation or a filesystem operation failed.
    System,
    /// A future worker failure that cannot be interpreted as successful persistence.
    Unsupported,
}
impl From<&sdk::storage_worker::WorkerError> for FfiWorkerFailure {
    fn from(value: &sdk::storage_worker::WorkerError) -> Self {
        use sdk::storage_worker::WorkerError as E;
        match value {
            E::AdmissionClosed => Self::AdmissionClosed,
            E::DatabaseClosed => Self::DatabaseClosed,
            E::Sqlite { code } => Self::Sqlite { code: *code },
            E::Initialization => Self::Initialization,
            E::NewerSchema { found, supported } => Self::NewerSchema {
                found: *found,
                supported: *supported,
            },
            E::IntegrityCheckFailed => Self::IntegrityCheckFailed,
            E::RowLimit => Self::RowLimit,
            E::TurnDeadline => Self::TurnDeadline,
            E::ShutdownDeadline => Self::ShutdownDeadline,
            E::TransactionRejected => Self::TransactionRejected,
            E::CallbackPanicked => Self::CallbackPanicked,
            E::WorkerStopped => Self::WorkerStopped,
            E::RuntimeContext => Self::RuntimeContext,
            E::InvalidConfiguration => Self::InvalidConfiguration,
            E::AlreadyRegistered => Self::AlreadyRegistered,
            E::System => Self::System,
            _ => Self::Unsupported,
        }
    }
}
/// Disposable account-cache failure with generation and storage ownership preserved.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCacheFailure {
    /// This cache handle was closed for account removal or replacement.
    Closed,
    /// A newer connection generation claimed the same account cache.
    Superseded,
    /// A backend identity or serialized cache payload was malformed.
    InvalidData,
    /// An operation task stopped before returning its result.
    TaskStopped,
    /// The shared storage boundary refused or failed the operation.
    Storage {
        /// Sanitized original worker cause.
        reason: FfiWorkerFailure,
    },
    /// A future cache failure that this binding cannot represent more precisely.
    Unsupported,
}
impl From<&sdk::CacheError> for FfiCacheFailure {
    fn from(value: &sdk::CacheError) -> Self {
        match value {
            sdk::CacheError::Closed => Self::Closed,
            sdk::CacheError::Superseded => Self::Superseded,
            sdk::CacheError::InvalidData => Self::InvalidData,
            sdk::CacheError::TaskStopped => Self::TaskStopped,
            sdk::CacheError::Storage(reason) => Self::Storage {
                reason: reason.into(),
            },
            _ => Self::Unsupported,
        }
    }
}
