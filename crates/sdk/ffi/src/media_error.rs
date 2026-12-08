//! Sanitized media failures with preserved transport, storage and lifecycle causes.
use crate::error::{FfiError, FfiRequestFailure};
use papo_sdk_ui::sdk;

/// Why an account-scoped encoded representation could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiMediaError {
    #[error("media unavailable")]
    Unavailable,
    #[error("invalid media data")]
    InvalidData,
    #[error("media too large")]
    TooLarge,
    #[error("media filesystem operation failed")]
    Filesystem,
    #[error("media task stopped")]
    TaskStopped,
    #[error("invalid backend media identifier")]
    InvalidMediaId,
    #[error("invalid media range")]
    InvalidRange,
    #[error("media request failed")]
    Request { reason: FfiRequestFailure },
    #[error("media storage failed")]
    Storage { cause: FfiError },
    #[error("media session failed")]
    Session { cause: FfiError },
    #[error("media boundary capability unavailable")]
    Boundary { cause: FfiError },
    #[error("unrecognized media failure")]
    Unrecognized,
}
impl From<FfiError> for FfiMediaError {
    fn from(cause: FfiError) -> Self {
        Self::Boundary { cause }
    }
}
impl From<sdk::MediaError> for FfiMediaError {
    fn from(value: sdk::MediaError) -> Self {
        match value {
            sdk::MediaError::Unavailable => Self::Unavailable,
            sdk::MediaError::InvalidData => Self::InvalidData,
            sdk::MediaError::TooLarge => Self::TooLarge,
            sdk::MediaError::Filesystem => Self::Filesystem,
            sdk::MediaError::TaskStopped => Self::TaskStopped,
            sdk::MediaError::Transport(reason) => match reason {
                sdk::ApiMediaError::InvalidMediaId => Self::InvalidMediaId,
                sdk::ApiMediaError::InvalidRange => Self::InvalidRange,
                sdk::ApiMediaError::TooLarge => Self::TooLarge,
                sdk::ApiMediaError::Api(reason) => Self::Request {
                    reason: reason.into(),
                },
                _ => Self::Unrecognized,
            },
            sdk::MediaError::Storage(cause) => Self::Storage {
                cause: sdk::StorageError::from(cause).into(),
            },
            sdk::MediaError::Session(cause) => Self::Session {
                cause: cause.as_ref().into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
