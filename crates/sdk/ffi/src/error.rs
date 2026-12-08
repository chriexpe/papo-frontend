//! Sanitized typed boundary failures; the SDK retains retry, uncertainty and authorization policy.

use papo_sdk_ui::sdk as sdk;

/// Translation/lifecycle failures retain distinct actionable SDK causes.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("invalid input")]
    InvalidInput,
    #[error("capability closed")]
    Closed,
    #[error("observation cancelled")]
    Cancelled,
    #[error("capability already has an active request")]
    Busy,
    #[error("capability superseded")]
    Superseded,
    #[error("identity not found")]
    NotFound,
    #[error("account not verified")]
    Unverified,
    #[error("capability unavailable")]
    Unavailable,
    #[error("unsupported contract")]
    Unsupported,
    #[error("profile in use")]
    ProfileInUse,
    #[error("lifecycle operation requires an external thread")]
    RuntimeContext,
    #[error("executor failed")]
    Executor,
    #[error("request timed out")]
    Timeout,
    #[error("client failure: {reason:?}")]
    Client { reason: FfiClientFailure },
    #[error("storage failure: {reason:?}")]
    Storage { reason: FfiStorageFailure },
    #[error("credential failure: {reason:?}")]
    Credential { reason: FfiCredentialError },
    #[error("request failure: {reason:?}")]
    Request { reason: FfiRequestFailure },
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiClientFailure {
    Identity, ResourceData, ResourceRejected { group: crate::admission::FfiResourceGroup, fault: crate::admission::FfiAdmissionFault }, ProfileLimit, ReconcileOverflow,
    ReconcileRequired, HistoryLayout, Cache { reason: crate::storage_errors::FfiCacheFailure }, InvalidAuth, SignedOut, Configuration, Address, Gateway,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiStorageFailure {
    NewerSchema { found: i64 }, Io { kind: crate::io_error::FfiIoFailure }, Sqlite { code: Option<i32> }, Worker { reason: crate::storage_errors::FfiWorkerFailure }, InvalidState, NotFound, InvalidOrder, AlreadyExists,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCredentialFailure { Timeout, Canceled, Unavailable, AccessDenied, Failed, Unfenced }

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCredentialError {
    Failure { reason: FfiCredentialFailure },
    Uncertain { reason: FfiCredentialFailure },
    Superseded, Busy, UnknownAccount, Poisoned, Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiProblemKind {
    Unauthorized, InvalidCredentials, Forbidden, Banned, NotFound, InvalidParam,
    UsernameTaken, ServerAccessRequired, ResetLinkInvalid, ConnectionReused,
    ServerAlreadyExists, ChannelNameTaken, ChannelLimitReached, DirectMessageBlocked,
    RateLimited, PushAppUnsupported, Internal, Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRequestFailure {
    Address, Credentials, NotDispatched, Transport, Decode,
    Problem { status: u16, kind: FfiProblemKind },
    Http { status: u16 },
    Unsupported,
}

impl From<sdk::ApiProblemKind> for FfiProblemKind {
    fn from(value: sdk::ApiProblemKind) -> Self {
        use sdk::ApiProblemKind as K;
        match value {
            K::Unauthorized => Self::Unauthorized,
            K::InvalidCredentials => Self::InvalidCredentials,
            K::Forbidden => Self::Forbidden,
            K::Banned => Self::Banned,
            K::NotFound => Self::NotFound,
            K::InvalidParam => Self::InvalidParam,
            K::UsernameTaken => Self::UsernameTaken,
            K::ServerAccessRequired => Self::ServerAccessRequired,
            K::ResetLinkInvalid => Self::ResetLinkInvalid,
            K::ConnectionReused => Self::ConnectionReused,
            K::ServerAlreadyExists => Self::ServerAlreadyExists,
            K::ChannelNameTaken => Self::ChannelNameTaken,
            K::ChannelLimitReached => Self::ChannelLimitReached,
            K::DirectMessageBlocked => Self::DirectMessageBlocked,
            K::RateLimited => Self::RateLimited,
            K::PushAppUnsupported => Self::PushAppUnsupported,
            K::Internal => Self::Internal,
            _ => Self::Unknown,
        }
    }
}

impl From<sdk::ApiError> for FfiRequestFailure {
    fn from(value: sdk::ApiError) -> Self { Self::from(&value) }
}

impl From<&sdk::ApiError> for FfiRequestFailure {
    fn from(value: &sdk::ApiError) -> Self {
        match value {
            sdk::ApiError::Address => Self::Address,
            sdk::ApiError::Credentials => Self::Credentials,
            sdk::ApiError::NotDispatched => Self::NotDispatched,
            sdk::ApiError::Transport => Self::Transport,
            sdk::ApiError::Decode => Self::Decode,
            sdk::ApiError::Problem { status, problem } => Self::Problem { status: *status, kind: problem.kind().into() },
            sdk::ApiError::Http { status } => Self::Http { status: *status },
            _ => Self::Unsupported,
        }
    }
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
            E::Failure(reason) => Self::Failure { reason: reason.into() },
            E::Uncertain(reason) => Self::Uncertain { reason: reason.into() },
            E::Superseded => Self::Superseded,
            E::Busy => Self::Busy,
            E::UnknownAccount => Self::UnknownAccount,
            E::Poisoned => Self::Poisoned,
            _ => Self::Unsupported,
        }
    }
}

impl From<sdk::StorageError> for FfiError {
    fn from(value: sdk::StorageError) -> Self { Self::from(&value) }
}

impl From<&sdk::StorageError> for FfiError {
    fn from(value: &sdk::StorageError) -> Self {
        use sdk::StorageError as E;
        let reason = match value {
            E::ProfileInUse => return Self::ProfileInUse,
            E::RuntimeContext => return Self::RuntimeContext,
            E::NewerSchema { found } => FfiStorageFailure::NewerSchema { found: *found },
            E::Io(error) => FfiStorageFailure::Io { kind: error.kind().into() },
            E::Sqlite(error) => FfiStorageFailure::Sqlite { code: error.sqlite_error().map(|error| error.extended_code) },
            E::Worker(error) => FfiStorageFailure::Worker { reason: error.into() },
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
    fn from(value: sdk::ClientError) -> Self { Self::from(&value) }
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
            E::Timeout => return Self::Timeout,
            E::Storage(error) => return error.into(),
            E::Secret(reason) => return Self::Credential { reason: (*reason).into() },
            E::Api(reason) => return Self::Request { reason: reason.into() },
            E::Identity => FfiClientFailure::Identity,
            E::ResourceData => FfiClientFailure::ResourceData,
            E::ResourceRejected(value) => FfiClientFailure::ResourceRejected { group: value.group.into(), fault: value.fault.into() },
            E::ProfileLimit => FfiClientFailure::ProfileLimit,
            E::ReconcileOverflow => FfiClientFailure::ReconcileOverflow,
            E::ReconcileRequired => FfiClientFailure::ReconcileRequired,
            E::HistoryLayout => FfiClientFailure::HistoryLayout,
            E::Cache(reason) => FfiClientFailure::Cache { reason: reason.into() },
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
