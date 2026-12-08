//! Structured failures for pending copies and prepared edits.
use crate::{error::FfiError, export_error::FfiExportError, io_error::FfiIoFailure};
use papo_sdk_ui::sdk;

/// Why staging or preparation produced no usable file.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiStagingError {
    #[error("attachment too large")]
    TooLarge,
    #[error("attachment source unreadable")]
    Unreadable { kind: FfiIoFailure },
    #[error("attachment preparation cancelled")]
    Cancelled,
    #[error("outgoing staging allowance exhausted")]
    Budget,
    #[error("staging storage failed")]
    Storage,
    #[error("attachment edit refused")]
    Refused,
    #[error("attachment export failed")]
    Export { reason: FfiExportError },
    #[error("attachment capability unavailable")]
    Boundary { cause: FfiError },
    #[error("unrecognized staging failure")]
    Unrecognized,
}
impl From<FfiError> for FfiStagingError {
    fn from(cause: FfiError) -> Self {
        Self::Boundary { cause }
    }
}
impl From<sdk::StagingFailure> for FfiStagingError {
    fn from(value: sdk::StagingFailure) -> Self {
        match value {
            sdk::StagingFailure::TooLarge => Self::TooLarge,
            sdk::StagingFailure::Unreadable(kind) => Self::Unreadable { kind: kind.into() },
            sdk::StagingFailure::Cancelled => Self::Cancelled,
            sdk::StagingFailure::Budget => Self::Budget,
            sdk::StagingFailure::Storage => Self::Storage,
            sdk::StagingFailure::Refused => Self::Refused,
            sdk::StagingFailure::Export(reason) => Self::Export {
                reason: reason.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
