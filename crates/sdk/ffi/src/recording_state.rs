//! Voice-recording states are native SDK values, including the staged result and microphone arbitration.
use crate::attachments::FfiStagedAttachment;
use papo_sdk_ui::sdk;
use std::sync::Arc;
/// SDK recording RecordingEnd.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRecordingEnd {
    Stopped,
    LimitReached,
    MicrophoneTaken,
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
/// SDK recording DiscardReason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDiscardReason {
    Cancelled,
    Empty,
    Closed,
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
/// SDK recording RecordingFailure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRecordingFailure {
    MicrophoneUnavailable,
    MicrophoneBusy,
    DeviceFailed,
    Unsupported,
    Lost,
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
    Starting,
    Recording {
        elapsed_ms: u64,
        levels: Vec<i8>,
    },
    Finishing {
        elapsed_ms: u64,
    },
    Completed {
        staged: Arc<FfiStagedAttachment>,
        name: String,
        duration_ms: u64,
        ended: FfiRecordingEnd,
    },
    Discarded {
        reason: FfiDiscardReason,
    },
    Failed {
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
