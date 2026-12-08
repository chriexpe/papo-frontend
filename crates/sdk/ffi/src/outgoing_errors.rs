//! Typed durable outgoing admission failures; no debug strings cross the boundary.
use crate::{
    av_error::FfiAvError, error::FfiError, export_error::FfiExportError,
    image_error::FfiImageError, io_error::FfiIoFailure,
};
use papo_sdk_ui::sdk;

/// Why outgoing work could not be admitted or changed.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
pub enum FfiOutgoingError {
    #[error("outgoing failure: InvalidInput")]
    /// The outgoing request violates a shared SDK input constraint.
    InvalidInput,
    #[error("outgoing failure: NotFound")]
    /// The requested operation, draft or attachment is no longer present.
    NotFound,
    #[error("outgoing failure: AlreadyExists")]
    /// The local operation identity has already been admitted.
    AlreadyExists,
    #[error("outgoing failure: InvalidState")]
    /// The operation cannot accept this command in its current state.
    InvalidState,
    #[error("outgoing failure: DuplicateRisk")]
    /// Retry could duplicate a request whose server outcome is unknown.
    DuplicateRisk,
    #[error("outgoing failure: StaleDraft")]
    /// The expected draft revision no longer matches the durable draft.
    StaleDraft,
    #[error("outgoing failure: Budget")]
    /// The account outgoing-storage budget has insufficient room.
    Budget,
    #[error("outgoing failure: InvalidData")]
    /// Stored outgoing data failed validation.
    InvalidData,
    #[error("attachment source read failed")]
    /// An attachment source failed while being read.
    Source {
        /// Portable source I/O category.
        kind: FfiIoFailure,
    },
    #[error("image preparation failed")]
    /// Image inspection, cleaning or transformation refused the input.
    Image {
        /// Original typed media failure.
        reason: FfiImageError,
    },
    #[error("container preparation failed")]
    /// Container inspection, cleaning or trimming failed.
    Media {
        /// Original typed media failure.
        reason: FfiAvError,
    },
    #[error("export failed")]
    /// The shared video planner or native exporter refused or failed the edit.
    Export {
        /// Original typed media failure.
        reason: FfiExportError,
    },
    #[error("durable storage failed")]
    /// Durable storage failed while admitting or changing the operation.
    Storage {
        /// Original typed storage, session or boundary failure.
        reason: FfiError,
    },
    #[error("session failed")]
    /// The exact account session can no longer perform the operation.
    Session {
        /// Original typed storage, session or boundary failure.
        reason: FfiError,
    },
    #[error("boundary admission failed")]
    /// The foreign representation or owned capability cannot be admitted.
    Boundary {
        /// Original typed storage, session or boundary failure.
        reason: FfiError,
    },
    #[error("unrecognized outgoing failure")]
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<FfiError> for FfiOutgoingError {
    fn from(cause: FfiError) -> Self {
        Self::Boundary { reason: cause }
    }
}
impl From<sdk::OutgoingError> for FfiOutgoingError {
    fn from(value: sdk::OutgoingError) -> Self {
        (&value).into()
    }
}
impl From<&sdk::OutgoingError> for FfiOutgoingError {
    fn from(value: &sdk::OutgoingError) -> Self {
        match value {
            sdk::OutgoingError::InvalidInput => Self::InvalidInput,
            sdk::OutgoingError::NotFound => Self::NotFound,
            sdk::OutgoingError::AlreadyExists => Self::AlreadyExists,
            sdk::OutgoingError::InvalidState => Self::InvalidState,
            sdk::OutgoingError::DuplicateRisk => Self::DuplicateRisk,
            sdk::OutgoingError::StaleDraft => Self::StaleDraft,
            sdk::OutgoingError::Budget => Self::Budget,
            sdk::OutgoingError::InvalidData => Self::InvalidData,
            sdk::OutgoingError::Source(kind) => Self::Source {
                kind: (*kind).into(),
            },
            sdk::OutgoingError::Image(reason) => Self::Image {
                reason: reason.clone().into(),
            },
            sdk::OutgoingError::Media(reason) => Self::Media {
                reason: reason.clone().into(),
            },
            sdk::OutgoingError::Export(reason) => Self::Export {
                reason: (*reason).into(),
            },
            sdk::OutgoingError::Storage(cause) => Self::Storage {
                reason: cause.into(),
            },
            sdk::OutgoingError::Session(cause) => Self::Session {
                reason: cause.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
