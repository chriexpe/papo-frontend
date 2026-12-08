//! Typed call status values; transmission intent, capture, transport and quality stay distinct.

use papo_sdk_ui::sdk as sdk;

/// Foreign representation of the SDK `MediaTransportState` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMediaTransportState {
    /// Transport not yet negotiating.
    New,
    /// ICE/DTLS negotiation underway.
    Connecting,
    /// Media transport connected.
    Connected,
    /// Temporarily disconnected; recovery may occur.
    Disconnected,
    /// Transport permanently failed.
    Failed,
    /// Transport closed.
    Closed,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::MediaTransportState> for FfiMediaTransportState {
    fn from(value: sdk::MediaTransportState) -> Self {
        match value {
            sdk::MediaTransportState::New => Self::New,
            sdk::MediaTransportState::Connecting => Self::Connecting,
            sdk::MediaTransportState::Connected => Self::Connected,
            sdk::MediaTransportState::Disconnected => Self::Disconnected,
            sdk::MediaTransportState::Failed => Self::Failed,
            sdk::MediaTransportState::Closed => Self::Closed,
            _ => Self::Unrecognized,
        }
    }
}

/// Foreign representation of the SDK `CaptureState` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCaptureState {
    /// Device stopped or unopened.
    Inactive,
    /// Device actively capturing.
    Active,
    /// Device could not open or was lost.
    Unavailable,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::CaptureState> for FfiCaptureState {
    fn from(value: sdk::CaptureState) -> Self {
        match value {
            sdk::CaptureState::Inactive => Self::Inactive,
            sdk::CaptureState::Active => Self::Active,
            sdk::CaptureState::Unavailable => Self::Unavailable,
            _ => Self::Unrecognized,
        }
    }
}

/// Foreign representation of the SDK `MicTransmission` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMicTransmission {
    /// No microphone audio is sent.
    Off,
    /// Microphone open, waiting for push to talk.
    Waiting,
    /// Microphone transmission enabled.
    Sending,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::MicTransmission> for FfiMicTransmission {
    fn from(value: sdk::MicTransmission) -> Self {
        match value {
            sdk::MicTransmission::Off => Self::Off,
            sdk::MicTransmission::Waiting => Self::Waiting,
            sdk::MicTransmission::Sending => Self::Sending,
            _ => Self::Unrecognized,
        }
    }
}

/// Foreign representation of the SDK `ConnectionQuality` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiConnectionQuality {
    /// No measured value exceeds SDK quality thresholds.
    Good,
    /// SDK hysteresis reports likely degraded voice.
    Weak,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::ConnectionQuality> for FfiConnectionQuality {
    fn from(value: sdk::ConnectionQuality) -> Self {
        match value {
            sdk::ConnectionQuality::Good => Self::Good,
            sdk::ConnectionQuality::Weak => Self::Weak,
            _ => Self::Unrecognized,
        }
    }
}

/// Foreign representation of the SDK `SendAdaptation` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSendAdaptation {
    /// Measured network capacity governs the send rate.
    Active,
    /// Fixed rates because adaptation is unavailable.
    Unavailable,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::SendAdaptation> for FfiSendAdaptation {
    fn from(value: sdk::SendAdaptation) -> Self {
        match value {
            sdk::SendAdaptation::Active => Self::Active,
            sdk::SendAdaptation::Unavailable => Self::Unavailable,
            _ => Self::Unrecognized,
        }
    }
}

/// Foreign representation of the SDK `VideoCodec` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiVideoCodec {
    /// VP8.
    Vp8,
    /// VP9.
    Vp9,
    /// H.264.
    H264,
    /// Backend codec not recognized.
    Unknown,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::VideoCodec> for FfiVideoCodec {
    fn from(value: sdk::VideoCodec) -> Self {
        match value {
            sdk::VideoCodec::Vp8 => Self::Vp8,
            sdk::VideoCodec::Vp9 => Self::Vp9,
            sdk::VideoCodec::H264 => Self::H264,
            sdk::VideoCodec::Unknown => Self::Unknown,
            _ => Self::Unrecognized,
        }
    }
}
