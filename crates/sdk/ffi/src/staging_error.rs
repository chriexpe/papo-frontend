//! Structured failures for pending copies and prepared edits.
use crate::{error::FfiError, export_error::FfiExportError, io_error::FfiIoFailure};
use papo_sdk_ui::sdk;

/// Why staging or preparation produced no usable file.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiStagingError {
    #[error("attachment too large")]
    /// The attachment exceeds the SDK attachment-size ceiling.
    TooLarge,
    #[error("attachment source unreadable")]
    /// The source reader failed before staging completed.
    Unreadable {
        /// Portable source I/O category.
        kind: FfiIoFailure,
    },
    #[error("attachment preparation cancelled")]
    /// The last owner cancelled staging or preparation before completion.
    Cancelled,
    #[error("outgoing staging allowance exhausted")]
    /// The account staging allowance cannot admit this attachment.
    Budget,
    #[error("staging storage failed")]
    /// The SDK could not persist the staged bytes or their metadata.
    Storage,
    #[error("attachment edit refused")]
    /// The requested edit cannot be safely applied to this source.
    Refused,
    #[error("attachment export failed")]
    /// The media exporter refused or failed the preparation.
    Export {
        /// Original typed export refusal or execution failure.
        reason: FfiExportError,
    },
    #[error("attachment capability unavailable")]
    /// The foreign input or capability is unavailable or invalid.
    Boundary {
        /// Boundary lifecycle or input-validation cause.
        reason: FfiError,
    },
    #[error("unrecognized staging failure")]
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<FfiError> for FfiStagingError {
    fn from(cause: FfiError) -> Self {
        Self::Boundary { reason: cause }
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
