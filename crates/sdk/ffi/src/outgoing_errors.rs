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
    InvalidInput,
    #[error("outgoing failure: NotFound")]
    NotFound,
    #[error("outgoing failure: AlreadyExists")]
    AlreadyExists,
    #[error("outgoing failure: InvalidState")]
    InvalidState,
    #[error("outgoing failure: DuplicateRisk")]
    DuplicateRisk,
    #[error("outgoing failure: StaleDraft")]
    StaleDraft,
    #[error("outgoing failure: Budget")]
    Budget,
    #[error("outgoing failure: InvalidData")]
    InvalidData,
    #[error("attachment source read failed")]
    Source { kind: FfiIoFailure },
    #[error("image preparation failed")]
    Image { reason: FfiImageError },
    #[error("container preparation failed")]
    Media { reason: FfiAvError },
    #[error("export failed")]
    Export { reason: FfiExportError },
    #[error("durable storage failed")]
    Storage { cause: FfiError },
    #[error("session failed")]
    Session { cause: FfiError },
    #[error("boundary admission failed")]
    Boundary { cause: FfiError },
    #[error("unrecognized outgoing failure")]
    Unrecognized,
}
impl From<FfiError> for FfiOutgoingError {
    fn from(cause: FfiError) -> Self {
        Self::Boundary { cause }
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
                cause: cause.into(),
            },
            sdk::OutgoingError::Session(cause) => Self::Session {
                cause: cause.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
