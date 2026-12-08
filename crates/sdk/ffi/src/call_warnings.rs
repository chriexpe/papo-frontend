//! Nonterminal call warnings and explicit device fallback reasons.

use papo_sdk_ui::sdk;

/// Foreign representation of the SDK `FallbackReason` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiFallbackReason {
    /// Chosen device absent when requested.
    Unavailable,
    /// Chosen device disappeared while in use.
    Disconnected,
}

impl From<sdk::FallbackReason> for FfiFallbackReason {
    fn from(value: sdk::FallbackReason) -> Self {
        match value {
            sdk::FallbackReason::Unavailable => Self::Unavailable,
            sdk::FallbackReason::Disconnected => Self::Disconnected,
        }
    }
}

/// SDK warning, kept separate from attempt failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCallWarning {
    /// SDK `MicrophoneUnavailable` warning.
    MicrophoneUnavailable,
    /// SDK `AudioProcessingUnavailable` warning.
    AudioProcessingUnavailable,
    /// SDK `SpeechDetectionUnavailable` warning.
    SpeechDetectionUnavailable,
    /// SDK `CameraUnavailable` warning.
    CameraUnavailable,
    /// SDK `CameraBusy` warning.
    CameraBusy,
    /// SDK `ScreenShareFailed` warning.
    ScreenShareFailed,
    /// SDK `CodecFallback` warning.
    CodecFallback,
    /// SDK `IceDisconnected` warning.
    IceDisconnected,
    /// SDK `VideoSlotsFull` warning.
    VideoSlotsFull,
    /// SDK `RateLimited` warning.
    RateLimited,
    /// System default stands in for the chosen device.
    MicrophoneFellBack {
        /// Whether it was absent or disconnected.
        reason: FfiFallbackReason,
    },
    /// System default stands in for the chosen device.
    SpeakerFellBack {
        /// Whether it was absent or disconnected.
        reason: FfiFallbackReason,
    },
    /// New SDK warning not recognized by this binding.
    Unrecognized,
}

impl From<sdk::CallWarning> for FfiCallWarning {
    fn from(value: sdk::CallWarning) -> Self {
        match value {
            sdk::CallWarning::MicrophoneUnavailable => Self::MicrophoneUnavailable,
            sdk::CallWarning::AudioProcessingUnavailable => Self::AudioProcessingUnavailable,
            sdk::CallWarning::SpeechDetectionUnavailable => Self::SpeechDetectionUnavailable,
            sdk::CallWarning::CameraUnavailable => Self::CameraUnavailable,
            sdk::CallWarning::CameraBusy => Self::CameraBusy,
            sdk::CallWarning::ScreenShareFailed => Self::ScreenShareFailed,
            sdk::CallWarning::CodecFallback => Self::CodecFallback,
            sdk::CallWarning::IceDisconnected => Self::IceDisconnected,
            sdk::CallWarning::VideoSlotsFull => Self::VideoSlotsFull,
            sdk::CallWarning::RateLimited => Self::RateLimited,
            sdk::CallWarning::MicrophoneFellBack(reason) => Self::MicrophoneFellBack {
                reason: reason.into(),
            },
            sdk::CallWarning::SpeakerFellBack(reason) => Self::SpeakerFellBack {
                reason: reason.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
