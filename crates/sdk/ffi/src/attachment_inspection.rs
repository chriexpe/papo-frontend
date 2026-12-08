//! Attachment inspection and exact audio trim grids supplied by the shared SDK.
use crate::{
    attachment_edit::FfiTrimRange, attachments::FfiStagedAttachment,
    outgoing_errors::FfiOutgoingError, session::FfiSession,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;
/// Image encoding recognized by the SDK header inspector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiImageFormat {
    /// JPEG still-image encoding.
    Jpeg,
    /// PNG image encoding.
    Png,
    /// GIF image encoding, including animated files.
    Gif,
    /// `WebP` image encoding, including animated files.
    Webp,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::ImageFormat> for FfiImageFormat {
    fn from(v: sdk::ImageFormat) -> Self {
        match v {
            sdk::ImageFormat::Jpeg => Self::Jpeg,
            sdk::ImageFormat::Png => Self::Png,
            sdk::ImageFormat::Gif => Self::Gif,
            sdk::ImageFormat::Webp => Self::Webp,
            _ => Self::Unrecognized,
        }
    }
}
/// Audio or video container recognized by the SDK cleaner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMediaContainer {
    /// Ogg page-based container.
    Ogg,
    /// RIFF WAVE audio container.
    Wav,
    /// Native FLAC audio container.
    Flac,
    /// MP3 audio stream.
    Mp3,
    /// ISO base-media container, including MP4 and M4A.
    Mp4,
    /// Matroska or `WebM` container.
    Matroska,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::MediaContainer> for FfiMediaContainer {
    fn from(v: sdk::MediaContainer) -> Self {
        match v {
            sdk::MediaContainer::Ogg => Self::Ogg,
            sdk::MediaContainer::Wav => Self::Wav,
            sdk::MediaContainer::Flac => Self::Flac,
            sdk::MediaContainer::Mp3 => Self::Mp3,
            sdk::MediaContainer::Mp4 => Self::Mp4,
            sdk::MediaContainer::Matroska => Self::Matroska,
            _ => Self::Unrecognized,
        }
    }
}
/// Header facts, without decoded pixels.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiImageInfo {
    /// Detected encoding from the file contents.
    pub format: FfiImageFormat,
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Whether the header identifies multiple animation frames.
    pub animated: bool,
}
impl From<sdk::ImageInfo> for FfiImageInfo {
    fn from(v: sdk::ImageInfo) -> Self {
        Self {
            format: v.format.into(),
            width: v.width,
            height: v.height,
            animated: v.animated,
        }
    }
}
/// An exact rational codec-frame grid. Foreign code never approximates its snap arithmetic.
#[derive(uniffi::Object)]
pub struct FfiTrimGrid {
    inner: sdk::TrimGrid,
}
#[uniffi::export]
impl FfiTrimGrid {
    /// First supported cut position on the original timeline, in microseconds.
    #[must_use]
    pub fn start_us(&self) -> u64 {
        self.inner.start_us()
    }
    /// Duration of the source interval represented by this grid, in microseconds.
    #[must_use]
    pub fn duration_us(&self) -> u64 {
        self.inner.duration_us()
    }
    /// Approximate codec-frame duration in microseconds; use snap for exact rational rounding.
    #[must_use]
    pub fn frame_us(&self) -> u64 {
        self.inner.frame_us()
    }
    /// Snap a requested interval using the exact SDK codec grid; returns no range when nothing
    /// remains.
    pub fn snap(&self, range: FfiTrimRange) -> Option<FfiTrimRange> {
        self.inner.snap(range.into()).map(Into::into)
    }
}
/// A cleanable audio/video container and, when available, its exact cut grid.
#[derive(Clone, uniffi::Record)]
pub struct FfiMediaInfo {
    /// Container recognized from the source bytes.
    pub container: FfiMediaContainer,
    /// Exact codec-frame grid when safe lossless trimming is supported.
    pub trimming: Option<Arc<FfiTrimGrid>>,
}
impl From<sdk::MediaInfo> for FfiMediaInfo {
    fn from(v: sdk::MediaInfo) -> Self {
        Self {
            container: v.container.into(),
            trimming: v.trimming.map(|inner| Arc::new(FfiTrimGrid { inner })),
        }
    }
}
/// Structural inspection supplied by the SDK's attachment pipeline.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAttachmentInspection {
    /// The source is an image supported by the SDK inspector.
    Image {
        /// Facts read by the SDK from the immutable source.
        info: FfiImageInfo,
    },
    /// The source is a supported audio or video container.
    Media {
        /// Facts read by the SDK from the immutable source.
        info: FfiMediaInfo,
    },
    /// The source is not a recognized cleanable image or media container.
    Other,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::AttachmentInspection> for FfiAttachmentInspection {
    fn from(v: sdk::AttachmentInspection) -> Self {
        match v {
            sdk::AttachmentInspection::Image(info) => Self::Image { info: info.into() },
            sdk::AttachmentInspection::Media(info) => Self::Media { info: info.into() },
            sdk::AttachmentInspection::Other => Self::Other,
            _ => Self::Unrecognized,
        }
    }
}
#[uniffi::export]
impl FfiSession {
    /// Inspect a captured staged source without decoding pixels or changing its bytes.
    ///
    /// # Errors
    /// Preserves SDK source, format, storage and session failures; a released source returns a
    /// boundary closure error.
    pub async fn inspect_attachment(
        &self,
        source: Arc<FfiStagedAttachment>,
    ) -> Result<FfiAttachmentInspection, FfiOutgoingError> {
        Ok(self
            .inner
            .outgoing()
            .inspect_attachment(&source.capture()?)
            .await?
            .into())
    }
    /// Read image header facts from a captured immutable staged source.
    ///
    /// # Errors
    /// Preserves SDK source, format, storage and session failures; a released source returns a
    /// boundary closure error.
    pub async fn inspect_image(
        &self,
        source: Arc<FfiStagedAttachment>,
    ) -> Result<FfiImageInfo, FfiOutgoingError> {
        Ok(self
            .inner
            .outgoing()
            .inspect_image(&source.capture()?)
            .await?
            .into())
    }
}
