//! Structured export refusals and failures, including consent for reduced resolution.
use crate::io_error::FfiIoFailure;
use papo_sdk_ui::sdk;

/// A refusal by the SDK's pure export planner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiExportRefusal {
    #[error("export refused: NothingToDo")]
    /// The edit does not request a trim or size change.
    NothingToDo,
    #[error("export refused: NoVideo")]
    /// The probe found no video stream.
    NoVideo,
    #[error("export refused: RangeTooShort")]
    /// The requested interval is empty or shorter than the SDK minimum.
    RangeTooShort,
    #[error("export refused: NoTools")]
    /// No native media exporter is available on this host.
    NoTools,
    #[error("export refused: NoEncoder")]
    /// The requested result requires an encoder that is unavailable.
    NoEncoder,
    #[error("export refused: CannotCopy")]
    /// The source container requires re-encoding rather than a lossless copy.
    CannotCopy,
    #[error("export refused: HighBitDepth")]
    /// The available encoder would lose source pixel precision.
    HighBitDepth,
    #[error("export refused: Chroma")]
    /// The available encoder would change the source chroma sampling.
    Chroma,
    #[error("export refused: ExtraStreams")]
    /// Re-encoding would discard subtitle or data streams that must be kept.
    ExtraStreams,
    #[error("export refused: TooSmall")]
    /// No permitted resolution can fit the requested duration under the ceiling.
    TooSmall,
    #[error("export needs lower resolution")]
    /// Meeting the ceiling requires the sender to accept a lower resolution.
    NeedsLowerResolution {
        /// Highest shorter display side that fits, in pixels; explicit sender consent is
        /// required.
        short_side: u32,
    },
    #[error("unrecognized export refusal")]
    /// A future SDK value that this binding cannot interpret.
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
    /// Native export tools are unavailable.
    Unavailable,
    /// The native exporter cannot perform the planned operation.
    Unsupported,
    /// The encoded output exceeds the plan byte ceiling.
    OverLimit,
    /// The output failed verification and cannot be used.
    BadOutput,
    /// Native execution exceeded the bounded export deadline.
    TimedOut,
    /// Cancellation or account closure stopped the export.
    Stopped,
    /// The native tools failed without a more specific portable category.
    Failed,
    /// A filesystem operation required by the exporter failed.
    Io {
        /// Portable I/O category without tool output or paths.
        kind: FfiIoFailure,
    },
    /// A future SDK value that this binding cannot interpret.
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
    /// The host supplied no media-export port.
    Unavailable,
    #[error("export refused")]
    /// The shared planner rejected the requested edit before execution.
    Refused {
        /// Original typed planning refusal or execution failure.
        reason: FfiExportRefusal,
    },
    #[error("export failed")]
    /// The native exporter did not produce an accepted result.
    Failed {
        /// Original typed planning refusal or execution failure.
        reason: FfiExportFailure,
    },
    #[error("unrecognized export error")]
    /// A future SDK value that this binding cannot interpret.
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
