//! Voice-recording states are native SDK values, including the staged result and microphone arbitration.
use crate::attachments::FfiStagedAttachment;
use papo_sdk_ui::sdk;
use std::sync::Arc;
/// Why a valid recorded attachment stopped capturing audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRecordingEnd {
    /// The user requested a completed recording.
    Stopped,
    /// Recording stopped before exceeding its byte budget.
    LimitReached,
    /// A call took the shared microphone lease after retaining valid recorded audio.
    MicrophoneTaken,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::RecordingEnd> for FfiRecordingEnd {
    fn from(v: sdk::RecordingEnd) -> Self {
        match v {
            sdk::RecordingEnd::Stopped => Self::Stopped,
            sdk::RecordingEnd::LimitReached => Self::LimitReached,
            sdk::RecordingEnd::MicrophoneTaken => Self::MicrophoneTaken,
            _ => Self::Unrecognized,
        }
    }
}
/// Why the recording ended without keeping an attachment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDiscardReason {
    /// The user cancelled or released every recording owner.
    Cancelled,
    /// No audio was captured to retain.
    Empty,
    /// The account closed or its client shut down.
    Closed,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::DiscardReason> for FfiDiscardReason {
    fn from(v: sdk::DiscardReason) -> Self {
        match v {
            sdk::DiscardReason::Cancelled => Self::Cancelled,
            sdk::DiscardReason::Empty => Self::Empty,
            sdk::DiscardReason::Closed => Self::Closed,
            _ => Self::Unrecognized,
        }
    }
}
/// Why native recording failed and no attachment could be retained.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRecordingFailure {
    /// The native host could not open a microphone.
    MicrophoneUnavailable,
    /// Another native capture already owns the microphone.
    MicrophoneBusy,
    /// The microphone failed or disappeared during capture.
    DeviceFailed,
    /// The host cannot encode a voice recording.
    Unsupported,
    /// Encoding or writing the recording to staging failed.
    Lost,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::RecordingFailure> for FfiRecordingFailure {
    fn from(v: sdk::RecordingFailure) -> Self {
        match v {
            sdk::RecordingFailure::MicrophoneUnavailable => Self::MicrophoneUnavailable,
            sdk::RecordingFailure::MicrophoneBusy => Self::MicrophoneBusy,
            sdk::RecordingFailure::DeviceFailed => Self::DeviceFailed,
            sdk::RecordingFailure::Unsupported => Self::Unsupported,
            sdk::RecordingFailure::Lost => Self::Lost,
            _ => Self::Unrecognized,
        }
    }
}
/// Recording progress and terminal outcomes; level history is already bounded by the SDK.
#[derive(Clone, uniffi::Enum)]
pub enum FfiRecordingState {
    /// The native recorder is opening the microphone.
    Starting,
    /// The recorder is capturing and encoding audio.
    Recording {
        /// Encoded audio duration captured so far, in milliseconds.
        elapsed_ms: u64,
        /// Bounded level history in `dBov`, oldest first; minus 127 denotes no measurement.
        levels: Vec<i8>,
    },
    /// Capture stopped and the recorder is committing its final bytes.
    Finishing {
        /// Encoded audio duration captured so far, in milliseconds.
        elapsed_ms: u64,
    },
    /// A valid Ogg Opus attachment was staged under this account.
    Completed {
        /// Owned immutable recording bytes; retain or admit this capability to keep the file.
        staged: Arc<FfiStagedAttachment>,
        /// SDK-generated displayed filename based on the host local start time.
        name: String,
        /// Finished encoded duration in milliseconds.
        duration_ms: u64,
        /// Reason the valid recording stopped.
        ended: FfiRecordingEnd,
    },
    /// The recording ended without audio to keep and without a device failure.
    Discarded {
        /// Typed terminal discard or native-device failure reason.
        reason: FfiDiscardReason,
    },
    /// The native recorder failed and retained no attachment.
    Failed {
        /// Typed terminal discard or native-device failure reason.
        reason: FfiRecordingFailure,
    },
}
impl From<sdk::RecordingState> for FfiRecordingState {
    fn from(v: sdk::RecordingState) -> Self {
        match v {
            sdk::RecordingState::Starting => Self::Starting,
            sdk::RecordingState::Recording { elapsed_ms, levels } => Self::Recording {
                elapsed_ms,
                levels: levels.to_vec(),
            },
            sdk::RecordingState::Finishing { elapsed_ms } => Self::Finishing { elapsed_ms },
            sdk::RecordingState::Completed(v) => Self::Completed {
                staged: FfiStagedAttachment::from_sdk(v.staged),
                name: v.name,
                duration_ms: v.duration_ms,
                ended: v.ended.into(),
            },
            sdk::RecordingState::Discarded(reason) => Self::Discarded {
                reason: reason.into(),
            },
            sdk::RecordingState::Failed(reason) => Self::Failed {
                reason: reason.into(),
            },
        }
    }
}
