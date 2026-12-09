//! Typed owned-GIF acquisition/capacity failures; policy remains in the SDK expression/media owners.

use crate::{
    disk::FfiDiskError, error::FfiError, image_error::FfiImageError, media_error::FfiMediaError,
    outgoing_errors::FfiOutgoingError,
};
use papo_sdk_ui::sdk;

/// Why an owned GIF could not be acquired, favorited or selected.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiOwnedGifError {
    /// Source identity, revision or title violates the shared input contract.
    #[error("invalid owned GIF input")]
    InvalidInput,
    /// The exact account has no retained owned source with this identity.
    #[error("owned GIF unavailable")]
    Unavailable,
    /// The acquired complete representation is not a supported GIF.
    #[error("unsupported owned GIF")]
    Unsupported,
    /// The original exceeds the existing 100 MiB ceiling.
    #[error("owned GIF too large")]
    TooLarge,
    /// All 128 owned-favorite slots are occupied; none was silently deleted.
    #[error("owned GIF favorite limit reached")]
    FavoriteLimit,
    /// The existing ordinary profile budget cannot retain this acquisition.
    #[error("owned GIF capacity exhausted")]
    Capacity {
        /// Existing ordinary profile allowance in bytes.
        budget_bytes: u64,
        /// Physical ordinary allocation after permitted reclamation, in bytes.
        allocated_bytes: u64,
    },
    /// Acquisition was canceled before durable admission.
    #[error("owned GIF canceled")]
    Cancelled,
    /// Actual encoded GIF validation failed.
    #[error("owned GIF validation failed")]
    Image {
        /// Shared format/structure or image-source failure.
        reason: FfiImageError,
    },
    /// Account-mediated source acquisition or local encoded reading failed.
    #[error("owned GIF media failed")]
    Media {
        /// Original typed media failure.
        reason: FfiMediaError,
    },
    /// Profile measurement or permitted reclamation failed.
    #[error("owned GIF disk measurement failed")]
    Disk {
        /// Original profile-budget failure.
        reason: FfiDiskError,
    },
    /// Durable reference or filesystem publication failed.
    #[error("owned GIF storage failed")]
    Storage {
        /// Original typed storage failure.
        reason: FfiError,
    },
    /// Selection could not stage its ordinary attachment.
    #[error("owned GIF attachment failed")]
    Outgoing {
        /// Existing outgoing admission/source failure.
        reason: FfiOutgoingError,
    },
    /// Account/session ownership no longer permits this operation.
    #[error("owned GIF session failed")]
    Session {
        /// Original typed account-lifecycle failure.
        reason: FfiError,
    },
    /// A future shared failure that this binding cannot represent more precisely.
    #[error("unrecognized owned GIF failure")]
    Unrecognized,
}

impl From<sdk::OwnedGifError> for FfiOwnedGifError {
    fn from(value: sdk::OwnedGifError) -> Self {
        match value {
            sdk::OwnedGifError::InvalidInput => Self::InvalidInput,
            sdk::OwnedGifError::Unavailable => Self::Unavailable,
            sdk::OwnedGifError::Unsupported => Self::Unsupported,
            sdk::OwnedGifError::TooLarge => Self::TooLarge,
            sdk::OwnedGifError::FavoriteLimit => Self::FavoriteLimit,
            sdk::OwnedGifError::Capacity {
                budget_bytes,
                allocated_bytes,
            } => Self::Capacity {
                budget_bytes,
                allocated_bytes,
            },
            sdk::OwnedGifError::Cancelled => Self::Cancelled,
            sdk::OwnedGifError::Image(reason) => Self::Image {
                reason: reason.into(),
            },
            sdk::OwnedGifError::Media(reason) => Self::Media {
                reason: reason.into(),
            },
            sdk::OwnedGifError::Disk(reason) => Self::Disk {
                reason: reason.into(),
            },
            sdk::OwnedGifError::Storage(reason) => Self::Storage {
                reason: reason.into(),
            },
            sdk::OwnedGifError::Outgoing(reason) => Self::Outgoing {
                reason: reason.into(),
            },
            sdk::OwnedGifError::Session(reason) => Self::Session {
                reason: reason.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
