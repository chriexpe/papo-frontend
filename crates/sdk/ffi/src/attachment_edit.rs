//! Typed attachment choices; all interpretation and byte-writing policy stays in the SDK.
use crate::error::FfiError;
use papo_sdk_ui::sdk;

/// Anonymize choice persisted by the SDK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAnonymize {
    /// Keep the staged bytes without removing metadata.
    Off,
    /// Remove metadata; refuse formats the SDK cannot safely clean.
    Required,
    /// Clean recognized supported media; refuse damaged or unsupported media and leave
    /// unrelated file kinds unchanged.
    WhereSupported,
    /// A future SDK value that this binding cannot interpret.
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
            FfiAnonymize::Unrecognized => return Err(FfiError::Unsupported),
        })
    }
}
/// How a video cut may change its start boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTrimCut {
    /// Start at the preceding video keyframe and copy encoded frames without re-encoding.
    Lossless,
    /// Keep the requested video interval exactly by re-encoding once.
    Exact,
    /// A future SDK value that this binding cannot interpret.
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
            FfiTrimCut::Unrecognized => return Err(FfiError::Unsupported),
        })
    }
}
/// The frame-rate choice persisted with an attachment edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiFrameRateChoice {
    /// Preserve the source frame rate.
    Source,
    /// Drop frames to at most 30 frames per second in the source cadence; never duplicate
    /// frames.
    AtMost30,
    /// A future SDK value that this binding cannot interpret.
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
            FfiFrameRateChoice::Unrecognized => return Err(FfiError::Unsupported),
        })
    }
}
/// Desired video size, exactly as the SDK's planner understands it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSizeChoice {
    /// Do not re-encode solely to reduce size.
    Original,
    /// Respect a byte ceiling, copying a source that already fits.
    FitTo {
        /// Maximum encoded result size in bytes; the SDK also applies its attachment limit.
        max_bytes: u64,
    },
    /// Try one constant-quality compaction while preserving resolution, cadence, colour and
    /// audio tracks.
    Automatic {
        /// When true, attempt compaction only when the shared planner considers the video large
        /// for its content.
        only_if_large: bool,
        /// Maximum encoded result size in bytes; the SDK also applies its attachment limit.
        max_bytes: u64,
    },
    /// Allow the SDK to lower cadence, quality and resolution to produce a smaller file within
    /// the ceiling.
    Smaller {
        /// Maximum encoded result size in bytes; the SDK also applies its attachment limit.
        max_bytes: u64,
    },
    /// A future SDK value that this binding cannot interpret.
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
            FfiSizeChoice::Unrecognized => return Err(FfiError::Unsupported),
        })
    }
}
/// A crop in oriented image pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiCropRect {
    /// Left edge in pixels from the oriented image origin.
    pub x: u32,
    /// Top edge in pixels from the oriented image origin.
    pub y: u32,
    /// Number of pixels retained horizontally; must be nonzero.
    pub width: u32,
    /// Number of pixels retained vertically; must be nonzero.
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
    /// Inclusive start on the original timeline, in microseconds.
    pub start_us: u64,
    /// Exclusive end on the original timeline, in microseconds.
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
    /// Metadata-removal requirement applied by SDK preparation or admission.
    pub anonymize: FfiAnonymize,
    /// Use a random 15-character basename while retaining the extension; does not itself change
    /// bytes.
    pub random_name: bool,
    /// The displayed filename was already drawn by the SDK; preserve it if its shape remains
    /// valid.
    pub random_name_chosen: bool,
    /// Clockwise quarter turns, from zero through three, after the image orientation is
    /// applied.
    pub quarter_turns: u8,
    /// Pixels retained after orientation and the requested rotation; absent means the whole
    /// image.
    pub crop: Option<FfiCropRect>,
    /// Requested interval on the original timeline; absent retains its full duration.
    pub trim: Option<FfiTrimRange>,
    /// Whether a video cut may move to a keyframe or must re-encode for an exact boundary.
    pub cut: FfiTrimCut,
    /// The sender-selected video size policy; the SDK retains all budget and quality decisions.
    pub size: FfiSizeChoice,
    /// Shorter display side in pixels explicitly accepted by the sender when the size ceiling
    /// requires lower resolution.
    pub allow_height: Option<u32>,
    /// Frame-rate choice for re-encoding; the source cadence remains unchanged unless
    /// explicitly capped.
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
#[must_use]
pub fn default_attachment_edit() -> FfiAttachmentEdit {
    sdk::AttachmentEdit::default().into()
}

/// Draw a name with the SDK's length and extension policy.
#[uniffi::export]
///
/// # Errors
/// Preserves the SDK image-name failure if secure random bytes cannot be obtained.
pub fn random_attachment_name(name: &str) -> Result<String, crate::image_error::FfiImageError> {
    sdk::random_attachment_name(name).map_err(Into::into)
}
