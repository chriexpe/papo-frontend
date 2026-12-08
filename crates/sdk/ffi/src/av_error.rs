//! Container cleaning failures, retaining distinctions needed by attachment controls.
use crate::io_error::FfiIoFailure;
use papo_sdk_ui::sdk;
/// UnsupportedMedia reported by the SDK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiUnsupportedMedia {
    Container,
    Codec,
    Multiplexed,
    Rf64,
    Fragmented,
    Trim,
    Unrecognized,
}
impl From<sdk::UnsupportedMedia> for FfiUnsupportedMedia {
    fn from(value: sdk::UnsupportedMedia) -> Self {
        match value {
            sdk::UnsupportedMedia::Container => Self::Container,
            sdk::UnsupportedMedia::Codec => Self::Codec,
            sdk::UnsupportedMedia::Multiplexed => Self::Multiplexed,
            sdk::UnsupportedMedia::Rf64 => Self::Rf64,
            sdk::UnsupportedMedia::Fragmented => Self::Fragmented,
            sdk::UnsupportedMedia::Trim => Self::Trim,
            _ => Self::Unrecognized,
        }
    }
}

/// Why an audio or video file could not be cleaned.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiAvError {
    #[error("media format cannot be cleaned")]
    Unsupported { reason: FfiUnsupportedMedia },
    #[error("media structure not understood")]
    Malformed,
    #[error("no media in file")]
    Empty,
    #[error("prepared media is not clean")]
    NotClean,
    #[error("media filesystem operation failed")]
    Source { kind: FfiIoFailure },
    #[error("unrecognized container failure")]
    Unrecognized,
}
impl From<sdk::AvError> for FfiAvError {
    fn from(value: sdk::AvError) -> Self {
        match value {
            sdk::AvError::Unsupported(reason) => Self::Unsupported {
                reason: reason.into(),
            },
            sdk::AvError::Source(kind) => Self::Source { kind: kind.into() },
            sdk::AvError::Malformed => Self::Malformed,
            sdk::AvError::Empty => Self::Empty,
            sdk::AvError::NotClean => Self::NotClean,
            _ => Self::Unrecognized,
        }
    }
}
