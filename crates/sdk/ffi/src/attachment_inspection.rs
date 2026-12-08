//! Attachment inspection and exact audio trim grids supplied by the shared SDK.
use crate::{
    attachment_edit::FfiTrimRange, attachments::FfiStagedAttachment,
    outgoing_errors::FfiOutgoingError, session::FfiSession,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;
/// SDK-recognized ImageFormat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiImageFormat {
    Jpeg,
    Png,
    Gif,
    Webp,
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
/// SDK-recognized MediaContainer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMediaContainer {
    Ogg,
    Wav,
    Flac,
    Mp3,
    Mp4,
    Matroska,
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
    pub format: FfiImageFormat,
    pub width: u32,
    pub height: u32,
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
    pub fn start_us(&self) -> u64 {
        self.inner.start_us()
    }
    pub fn duration_us(&self) -> u64 {
        self.inner.duration_us()
    }
    pub fn frame_us(&self) -> u64 {
        self.inner.frame_us()
    }
    pub fn snap(&self, range: FfiTrimRange) -> Option<FfiTrimRange> {
        self.inner.snap(range.into()).map(Into::into)
    }
}
/// A cleanable audio/video container and, when available, its exact cut grid.
#[derive(Clone, uniffi::Record)]
pub struct FfiMediaInfo {
    pub container: FfiMediaContainer,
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
    Image { info: FfiImageInfo },
    Media { info: FfiMediaInfo },
    Other,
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
