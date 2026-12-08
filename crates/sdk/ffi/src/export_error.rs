//! Structured export refusals and failures, including consent for reduced resolution.
use crate::io_error::FfiIoFailure;
use papo_sdk_ui::sdk;

/// A refusal by the SDK's pure export planner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiExportRefusal {
    #[error("export refused: NothingToDo")]
    NothingToDo,
    #[error("export refused: NoVideo")]
    NoVideo,
    #[error("export refused: RangeTooShort")]
    RangeTooShort,
    #[error("export refused: NoTools")]
    NoTools,
    #[error("export refused: NoEncoder")]
    NoEncoder,
    #[error("export refused: CannotCopy")]
    CannotCopy,
    #[error("export refused: HighBitDepth")]
    HighBitDepth,
    #[error("export refused: Chroma")]
    Chroma,
    #[error("export refused: ExtraStreams")]
    ExtraStreams,
    #[error("export refused: TooSmall")]
    TooSmall,
    #[error("export needs lower resolution")]
    NeedsLowerResolution { short_side: u32 },
    #[error("unrecognized export refusal")]
    Unrecognized,
}
impl From<sdk::video_plan::ExportRefusal> for FfiExportRefusal {
    fn from(value: sdk::video_plan::ExportRefusal) -> Self {
        use sdk::video_plan::ExportRefusal as E;
        match value {
            E::NothingToDo => Self::NothingToDo,
            E::NoVideo => Self::NoVideo,
            E::RangeTooShort => Self::RangeTooShort,
            E::NoTools => Self::NoTools,
            E::NoEncoder => Self::NoEncoder,
            E::CannotCopy => Self::CannotCopy,
            E::HighBitDepth => Self::HighBitDepth,
            E::Chroma => Self::Chroma,
            E::ExtraStreams => Self::ExtraStreams,
            E::TooSmall => Self::TooSmall,
            E::NeedsLowerResolution { short_side } => Self::NeedsLowerResolution { short_side },
            _ => Self::Unrecognized,
        }
    }
}
/// Why an admitted export failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiExportFailure {
    Unavailable,
    Unsupported,
    OverLimit,
    BadOutput,
    TimedOut,
    Stopped,
    Failed,
    Io { kind: FfiIoFailure },
    Unrecognized,
}
impl From<sdk::ExportFailure> for FfiExportFailure {
    fn from(value: sdk::ExportFailure) -> Self {
        match value {
            sdk::ExportFailure::Unavailable => Self::Unavailable,
            sdk::ExportFailure::Unsupported => Self::Unsupported,
            sdk::ExportFailure::OverLimit => Self::OverLimit,
            sdk::ExportFailure::BadOutput => Self::BadOutput,
            sdk::ExportFailure::TimedOut => Self::TimedOut,
            sdk::ExportFailure::Stopped => Self::Stopped,
            sdk::ExportFailure::Failed => Self::Failed,
            sdk::ExportFailure::Io(kind) => Self::Io { kind: kind.into() },
            _ => Self::Unrecognized,
        }
    }
}
/// An export did not produce an admissible file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiExportError {
    #[error("media exporter unavailable")]
    Unavailable,
    #[error("export refused")]
    Refused { reason: FfiExportRefusal },
    #[error("export failed")]
    Failed { reason: FfiExportFailure },
    #[error("unrecognized export error")]
    Unrecognized,
}
impl From<sdk::ExportError> for FfiExportError {
    fn from(value: sdk::ExportError) -> Self {
        match value {
            sdk::ExportError::Unavailable => Self::Unavailable,
            sdk::ExportError::Refused(reason) => Self::Refused {
                reason: reason.into(),
            },
            sdk::ExportError::Failed(reason) => Self::Failed {
                reason: reason.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
