//! Container cleaning failures, retaining distinctions needed by attachment controls.
use crate::io_error::FfiIoFailure;
use papo_sdk_ui::sdk;
/// The precise container feature that prevents SDK cleaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiUnsupportedMedia {
    /// The recognized container cannot be safely cleaned.
    Container,
    /// The container carries an unsupported codec.
    Codec,
    /// The stream layout cannot be safely handled by this cleaner.
    Multiplexed,
    /// The RF64 extension is not supported by this cleaner.
    Rf64,
    /// The source is fragmented media that this path cannot rewrite.
    Fragmented,
    /// Lossless trimming is unsupported for this source.
    Trim,
    /// A future SDK value that this binding cannot interpret.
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
    /// A recognized media feature prevents safe cleaning.
    Unsupported {
        /// Unsupported feature reported by the SDK.
        reason: FfiUnsupportedMedia,
    },
    #[error("media structure not understood")]
    /// The container structure is invalid or cannot be understood.
    Malformed,
    #[error("no media in file")]
    /// The source contains no playable media.
    Empty,
    #[error("prepared media is not clean")]
    /// Verification found forbidden metadata after preparation.
    NotClean,
    #[error("media filesystem operation failed")]
    /// Reading or writing the media file failed.
    Source {
        /// Portable I/O category without a path or provider message.
        kind: FfiIoFailure,
    },
    #[error("unrecognized container failure")]
    /// A future SDK value that this binding cannot interpret.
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
