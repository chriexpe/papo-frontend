//! Existing SDK fixed-image dimensions and byte ceilings for native form presentation.

use papo_sdk_ui::sdk;

/// Existing fixed output role; native forms do not choose a new encoding policy.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiFixedImage {
    /// Account or webhook avatar.
    Avatar,
    /// Account profile banner.
    Banner,
    /// Server icon.
    ServerIcon,
    /// Custom emoji image.
    Emoji,
}

impl From<FfiFixedImage> for sdk::FixedImage {
    fn from(value: FfiFixedImage) -> Self {
        match value {
            FfiFixedImage::Avatar => Self::Avatar,
            FfiFixedImage::Banner => Self::Banner,
            FfiFixedImage::ServerIcon => Self::ServerIcon,
            FfiFixedImage::Emoji => Self::Emoji,
        }
    }
}

/// The shared fixed output geometry and encoded byte ceiling, not a prepared output estimate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiFixedImageLimits {
    /// Fixed raster width in pixels.
    pub width_px: u32,
    /// Fixed raster height in pixels.
    pub height_px: u32,
    /// Maximum encoded bytes accepted for this role.
    pub max_bytes: u64,
}

/// Returns the existing SDK limits without decoding or preparing the selected source.
#[uniffi::export]
#[must_use]
pub fn fixed_image_limits(target: FfiFixedImage) -> FfiFixedImageLimits {
    let target = sdk::FixedImage::from(target);
    let (width_px, height_px) = target.size();
    FfiFixedImageLimits {
        width_px,
        height_px,
        max_bytes: target.max_bytes() as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_keeps_shared_non_square_geometry_and_byte_ceiling() {
        let actual = fixed_image_limits(FfiFixedImage::Banner);
        let (width, height) = sdk::FixedImage::Banner.size();
        assert_eq!((actual.width_px, actual.height_px), (width, height));
        assert_ne!(actual.width_px, actual.height_px);
        assert_eq!(actual.max_bytes, sdk::FixedImage::Banner.max_bytes() as u64);
    }
}
