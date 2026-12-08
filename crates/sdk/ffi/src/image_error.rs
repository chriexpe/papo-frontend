//! Image cleaning and editing failures, preserving the SDK's refusal reasons.
use crate::io_error::FfiIoFailure;
use papo_sdk_ui::sdk;
/// UnsupportedImage reported by the SDK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiUnsupportedImage {
    Heic,
    Tiff,
    Raw,
    Other,
    Unrecognized,
}
impl From<sdk::UnsupportedFormat> for FfiUnsupportedImage {
    fn from(value: sdk::UnsupportedFormat) -> Self {
        match value {
            sdk::UnsupportedFormat::Heic => Self::Heic,
            sdk::UnsupportedFormat::Tiff => Self::Tiff,
            sdk::UnsupportedFormat::Raw => Self::Raw,
            sdk::UnsupportedFormat::Other => Self::Other,
            _ => Self::Unrecognized,
        }
    }
}

/// Why an image cannot be inspected, edited or anonymized.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiImageError {
    #[error("image format cannot be cleaned")]
    Unsupported { format: FfiUnsupportedImage },
    #[error("not an image")]
    NotAnImage,
    #[error("image structure not understood")]
    Malformed,
    #[error("animated image cannot be edited")]
    Animated,
    #[error("image too large")]
    TooLarge,
    #[error("invalid image edit")]
    InvalidEdit,
    #[error("image filesystem operation failed")]
    Source { kind: FfiIoFailure },
    #[error("unrecognized image failure")]
    Unrecognized,
}
impl From<sdk::ImageError> for FfiImageError {
    fn from(value: sdk::ImageError) -> Self {
        match value {
            sdk::ImageError::Unsupported(format) => Self::Unsupported {
                format: format.into(),
            },
            sdk::ImageError::Source(kind) => Self::Source { kind: kind.into() },
            sdk::ImageError::NotAnImage => Self::NotAnImage,
            sdk::ImageError::Malformed => Self::Malformed,
            sdk::ImageError::Animated => Self::Animated,
            sdk::ImageError::TooLarge => Self::TooLarge,
            sdk::ImageError::InvalidEdit => Self::InvalidEdit,
            _ => Self::Unrecognized,
        }
    }
}
