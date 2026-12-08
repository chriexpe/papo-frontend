//! Image cleaning and editing failures, preserving the SDK's refusal reasons.
use crate::io_error::FfiIoFailure;
use papo_sdk_ui::sdk;
/// A recognized image family that the SDK cannot safely clean.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiUnsupportedImage {
    /// HEIC or related HEIF image encoding.
    Heic,
    /// TIFF image encoding.
    Tiff,
    /// Camera raw image encoding.
    Raw,
    /// Another recognized image encoding without a safe cleaner.
    Other,
    /// A future SDK value that this binding cannot interpret.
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
    /// The recognized image family cannot be safely cleaned.
    Unsupported {
        /// Recognized but unsupported image family.
        format: FfiUnsupportedImage,
    },
    #[error("not an image")]
    /// The source bytes do not identify an image.
    NotAnImage,
    #[error("image structure not understood")]
    /// The image structure is invalid or cannot be understood.
    Malformed,
    #[error("animated image cannot be edited")]
    /// The requested pixel edit cannot preserve the animation.
    Animated,
    #[error("image too large")]
    /// The source exceeds the image decoder or output limits.
    TooLarge,
    #[error("invalid image edit")]
    /// The requested crop, rotation or fixed target is invalid.
    InvalidEdit,
    #[error("image filesystem operation failed")]
    /// Reading, writing or obtaining random-name entropy failed.
    Source {
        /// Portable I/O category without source paths.
        kind: FfiIoFailure,
    },
    #[error("unrecognized image failure")]
    /// A future SDK value that this binding cannot interpret.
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
