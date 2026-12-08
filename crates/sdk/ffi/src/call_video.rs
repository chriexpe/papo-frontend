//! Camera and screen transmission states and source kinds; no frames cross the binding.

use papo_sdk_ui::sdk as sdk;

/// Foreign representation of the SDK `CameraTransmission` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCameraTransmission {
    /// Awaiting backend confirmation of publication.
    Starting,
    /// Published and received by the backend.
    Sending,
    /// Publication retained while network capacity cannot carry it.
    SuspendedForBandwidth,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::CameraTransmission> for FfiCameraTransmission {
    fn from(value: sdk::CameraTransmission) -> Self {
        match value {
            sdk::CameraTransmission::Starting => Self::Starting,
            sdk::CameraTransmission::Sending => Self::Sending,
            sdk::CameraTransmission::SuspendedForBandwidth => Self::SuspendedForBandwidth,
            _ => Self::Unrecognized,
        }
    }
}

/// Foreign representation of the SDK `ScreenTransmission` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiScreenTransmission {
    /// Awaiting backend confirmation of publication.
    Starting,
    /// Published and received by the backend.
    Sending,
    /// Publication retained while network capacity cannot carry it.
    SuspendedForBandwidth,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::ScreenTransmission> for FfiScreenTransmission {
    fn from(value: sdk::ScreenTransmission) -> Self {
        match value {
            sdk::ScreenTransmission::Starting => Self::Starting,
            sdk::ScreenTransmission::Sending => Self::Sending,
            sdk::ScreenTransmission::SuspendedForBandwidth => Self::SuspendedForBandwidth,
            _ => Self::Unrecognized,
        }
    }
}

/// Foreign representation of the SDK `VideoKind` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiVideoKind {
    /// Camera video.
    Camera,
    /// Screen-share video.
    Screen,
}

impl From<sdk::VideoKind> for FfiVideoKind {
    fn from(value: sdk::VideoKind) -> Self {
        match value {
            sdk::VideoKind::Camera => Self::Camera,
            sdk::VideoKind::Screen => Self::Screen,
        }
    }
}

impl From<FfiVideoKind> for sdk::VideoKind {
    fn from(value: FfiVideoKind) -> Self {
        match value {
            FfiVideoKind::Camera => Self::Camera,
            FfiVideoKind::Screen => Self::Screen,
        }
    }
}

/// Foreign representation of the SDK `AudioSource` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAudioSource {
    /// Microphone audio.
    Microphone,
    /// Independent screen-share audio.
    Screen,
}

impl From<sdk::AudioSource> for FfiAudioSource {
    fn from(value: sdk::AudioSource) -> Self {
        match value {
            sdk::AudioSource::Microphone => Self::Microphone,
            sdk::AudioSource::Screen => Self::Screen,
        }
    }
}

impl From<FfiAudioSource> for sdk::AudioSource {
    fn from(value: FfiAudioSource) -> Self {
        match value {
            FfiAudioSource::Microphone => Self::Microphone,
            FfiAudioSource::Screen => Self::Screen,
        }
    }
}

/// Foreign representation of the SDK `SpeakingState` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSpeakingState {
    /// No backend active-speaker evidence yet.
    Unknown,
    /// Backend currently selects this unmuted participant.
    Selected,
    /// Known inactive or microphone muted.
    NotSelected,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::SpeakingState> for FfiSpeakingState {
    fn from(value: sdk::SpeakingState) -> Self {
        match value {
            sdk::SpeakingState::Unknown => Self::Unknown,
            sdk::SpeakingState::Selected => Self::Selected,
            sdk::SpeakingState::NotSelected => Self::NotSelected,
            _ => Self::Unrecognized,
        }
    }
}
