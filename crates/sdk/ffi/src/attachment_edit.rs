//! Typed attachment choices; all interpretation and byte-writing policy stays in the SDK.
use crate::error::FfiError;
use papo_sdk_ui::sdk;

/// Anonymize choice persisted by the SDK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAnonymize {
    Off,
    Required,
    WhereSupported,
    Unrecognized,
}
impl From<sdk::Anonymize> for FfiAnonymize {
    fn from(value: sdk::Anonymize) -> Self {
        match value {
            sdk::Anonymize::Off => Self::Off,
            sdk::Anonymize::Required => Self::Required,
            sdk::Anonymize::WhereSupported => Self::WhereSupported,
            _ => Self::Unrecognized,
        }
    }
}
impl TryFrom<FfiAnonymize> for sdk::Anonymize {
    type Error = FfiError;
    fn try_from(value: FfiAnonymize) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiAnonymize::Off => Self::Off,
            FfiAnonymize::Required => Self::Required,
            FfiAnonymize::WhereSupported => Self::WhereSupported,
            _ => return Err(FfiError::Unsupported),
        })
    }
}
/// TrimCut choice persisted by the SDK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTrimCut {
    Lossless,
    Exact,
    Unrecognized,
}
impl From<sdk::TrimCut> for FfiTrimCut {
    fn from(value: sdk::TrimCut) -> Self {
        match value {
            sdk::TrimCut::Lossless => Self::Lossless,
            sdk::TrimCut::Exact => Self::Exact,
            _ => Self::Unrecognized,
        }
    }
}
impl TryFrom<FfiTrimCut> for sdk::TrimCut {
    type Error = FfiError;
    fn try_from(value: FfiTrimCut) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiTrimCut::Lossless => Self::Lossless,
            FfiTrimCut::Exact => Self::Exact,
            _ => return Err(FfiError::Unsupported),
        })
    }
}
/// FrameRateChoice choice persisted by the SDK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiFrameRateChoice {
    Source,
    AtMost30,
    Unrecognized,
}
impl From<sdk::FrameRateChoice> for FfiFrameRateChoice {
    fn from(value: sdk::FrameRateChoice) -> Self {
        match value {
            sdk::FrameRateChoice::Source => Self::Source,
            sdk::FrameRateChoice::AtMost30 => Self::AtMost30,
            _ => Self::Unrecognized,
        }
    }
}
impl TryFrom<FfiFrameRateChoice> for sdk::FrameRateChoice {
    type Error = FfiError;
    fn try_from(value: FfiFrameRateChoice) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiFrameRateChoice::Source => Self::Source,
            FfiFrameRateChoice::AtMost30 => Self::AtMost30,
            _ => return Err(FfiError::Unsupported),
        })
    }
}
/// Desired video size, exactly as the SDK's planner understands it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSizeChoice {
    Original,
    FitTo { max_bytes: u64 },
    Automatic { only_if_large: bool, max_bytes: u64 },
    Smaller { max_bytes: u64 },
    Unrecognized,
}
impl From<sdk::SizeChoice> for FfiSizeChoice {
    fn from(value: sdk::SizeChoice) -> Self {
        match value {
            sdk::SizeChoice::Original => Self::Original,
            sdk::SizeChoice::FitTo { max_bytes } => Self::FitTo { max_bytes },
            sdk::SizeChoice::Automatic {
                only_if_large,
                max_bytes,
            } => Self::Automatic {
                only_if_large,
                max_bytes,
            },
            sdk::SizeChoice::Smaller { max_bytes } => Self::Smaller { max_bytes },
            _ => Self::Unrecognized,
        }
    }
}
impl TryFrom<FfiSizeChoice> for sdk::SizeChoice {
    type Error = FfiError;
    fn try_from(value: FfiSizeChoice) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiSizeChoice::Original => Self::Original,
            FfiSizeChoice::FitTo { max_bytes } => Self::FitTo { max_bytes },
            FfiSizeChoice::Automatic {
                only_if_large,
                max_bytes,
            } => Self::Automatic {
                only_if_large,
                max_bytes,
            },
            FfiSizeChoice::Smaller { max_bytes } => Self::Smaller { max_bytes },
            _ => return Err(FfiError::Unsupported),
        })
    }
}
/// A crop in oriented image pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiCropRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}
impl From<sdk::CropRect> for FfiCropRect {
    fn from(v: sdk::CropRect) -> Self {
        Self {
            x: v.x,
            y: v.y,
            width: v.width,
            height: v.height,
        }
    }
}
impl From<FfiCropRect> for sdk::CropRect {
    fn from(v: FfiCropRect) -> Self {
        Self {
            x: v.x,
            y: v.y,
            width: v.width,
            height: v.height,
        }
    }
}
/// A half-open interval on the original media timeline, in microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiTrimRange {
    pub start_us: u64,
    pub end_us: u64,
}
impl From<sdk::TrimRange> for FfiTrimRange {
    fn from(v: sdk::TrimRange) -> Self {
        Self {
            start_us: v.start_us,
            end_us: v.end_us,
        }
    }
}
impl From<FfiTrimRange> for sdk::TrimRange {
    fn from(v: FfiTrimRange) -> Self {
        Self {
            start_us: v.start_us,
            end_us: v.end_us,
        }
    }
}
/// The sender's edit, bound to an immutable staged source by SDK preparation/admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiAttachmentEdit {
    pub anonymize: FfiAnonymize,
    pub random_name: bool,
    pub random_name_chosen: bool,
    pub quarter_turns: u8,
    pub crop: Option<FfiCropRect>,
    pub trim: Option<FfiTrimRange>,
    pub cut: FfiTrimCut,
    pub size: FfiSizeChoice,
    pub allow_height: Option<u32>,
    pub frame_rate: FfiFrameRateChoice,
}
impl From<sdk::AttachmentEdit> for FfiAttachmentEdit {
    fn from(v: sdk::AttachmentEdit) -> Self {
        Self {
            anonymize: v.anonymize.into(),
            random_name: v.random_name,
            random_name_chosen: v.random_name_chosen,
            quarter_turns: v.quarter_turns,
            crop: v.crop.map(Into::into),
            trim: v.trim.map(Into::into),
            cut: v.cut.into(),
            size: v.size.into(),
            allow_height: v.allow_height,
            frame_rate: v.frame_rate.into(),
        }
    }
}
impl TryFrom<FfiAttachmentEdit> for sdk::AttachmentEdit {
    type Error = FfiError;
    fn try_from(v: FfiAttachmentEdit) -> Result<Self, Self::Error> {
        Ok(Self {
            anonymize: v.anonymize.try_into()?,
            random_name: v.random_name,
            random_name_chosen: v.random_name_chosen,
            quarter_turns: v.quarter_turns,
            crop: v.crop.map(Into::into),
            trim: v.trim.map(Into::into),
            cut: v.cut.try_into()?,
            size: v.size.try_into()?,
            allow_height: v.allow_height,
            frame_rate: v.frame_rate.try_into()?,
        })
    }
}
/// The SDK's unchanged-file defaults, so a foreign client never recreates them.
#[uniffi::export]
pub fn default_attachment_edit() -> FfiAttachmentEdit {
    sdk::AttachmentEdit::default().into()
}

/// Draw a name with the SDK's length and extension policy.
#[uniffi::export]
pub fn random_attachment_name(name: String) -> Result<String, crate::image_error::FfiImageError> {
    sdk::random_attachment_name(&name).map_err(Into::into)
}
