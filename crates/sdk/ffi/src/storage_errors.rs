//! Sanitized durable-worker and disposable-cache causes, including shutdown uncertainty.

use papo_sdk_ui::sdk;

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiWorkerFailure {
    AdmissionClosed,
    DatabaseClosed,
    Sqlite { code: Option<i32> },
    Initialization,
    NewerSchema { found: u32, supported: u32 },
    IntegrityCheckFailed,
    RowLimit,
    TurnDeadline,
    ShutdownDeadline,
    TransactionRejected,
    CallbackPanicked,
    WorkerStopped,
    RuntimeContext,
    InvalidConfiguration,
    AlreadyRegistered,
    System,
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
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCacheFailure {
    Closed,
    Superseded,
    InvalidData,
    TaskStopped,
    Storage { reason: FfiWorkerFailure },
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
