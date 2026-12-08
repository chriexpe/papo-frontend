//! Typed call settings and their lossless boundary conversion; policy and clamping remain SDK-owned.

use crate::error::FfiError;
use papo_sdk_ui::sdk;

/// Foreign representation of the SDK `NoiseSuppressionLevel` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNoiseSuppressionLevel {
    /// Light suppression.
    Low,
    /// Balanced suppression.
    Moderate,
    /// Stronger suppression.
    High,
    /// Strongest suppression.
    VeryHigh,
}

impl From<sdk::NoiseSuppressionLevel> for FfiNoiseSuppressionLevel {
    fn from(value: sdk::NoiseSuppressionLevel) -> Self {
        match value {
            sdk::NoiseSuppressionLevel::Low => Self::Low,
            sdk::NoiseSuppressionLevel::Moderate => Self::Moderate,
            sdk::NoiseSuppressionLevel::High => Self::High,
            sdk::NoiseSuppressionLevel::VeryHigh => Self::VeryHigh,
        }
    }
}

impl From<FfiNoiseSuppressionLevel> for sdk::NoiseSuppressionLevel {
    fn from(value: FfiNoiseSuppressionLevel) -> Self {
        match value {
            FfiNoiseSuppressionLevel::Low => Self::Low,
            FfiNoiseSuppressionLevel::Moderate => Self::Moderate,
            FfiNoiseSuppressionLevel::High => Self::High,
            FfiNoiseSuppressionLevel::VeryHigh => Self::VeryHigh,
        }
    }
}

/// Foreign representation of the SDK `CameraFacing` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCameraFacing {
    /// Front-facing camera.
    Front,
    /// Rear-facing camera.
    Back,
}

impl From<sdk::CameraFacing> for FfiCameraFacing {
    fn from(value: sdk::CameraFacing) -> Self {
        match value {
            sdk::CameraFacing::Front => Self::Front,
            sdk::CameraFacing::Back => Self::Back,
        }
    }
}

impl From<FfiCameraFacing> for sdk::CameraFacing {
    fn from(value: FfiCameraFacing) -> Self {
        match value {
            FfiCameraFacing::Front => Self::Front,
            FfiCameraFacing::Back => Self::Back,
        }
    }
}

/// Foreign representation of the SDK `InputMode` contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiInputMode {
    /// Voice activity and sensitivity determine transmission.
    VoiceActivity,
    /// Explicit source holds determine transmission.
    PushToTalk,
    /// A newer SDK state this binding does not understand.
    Unrecognized,
}

impl From<sdk::InputMode> for FfiInputMode {
    fn from(value: sdk::InputMode) -> Self {
        match value {
            sdk::InputMode::VoiceActivity => Self::VoiceActivity,
            sdk::InputMode::PushToTalk => Self::PushToTalk,
            _ => Self::Unrecognized,
        }
    }
}

impl TryFrom<FfiInputMode> for sdk::InputMode {
    type Error = FfiError;

    fn try_from(value: FfiInputMode) -> Result<Self, Self::Error> {
        match value {
            FfiInputMode::VoiceActivity => Ok(Self::VoiceActivity),
            FfiInputMode::PushToTalk => Ok(Self::PushToTalk),
            FfiInputMode::Unrecognized => Err(FfiError::InvalidInput),
        }
    }
}

/// Microphone and sound intent, including the mute state restored when sound returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiLocalAudio {
    /// Microphone and sound on.
    Live,
    /// Microphone off and sound on.
    MicOff,
    /// Sound off; the SDK restores the prior microphone state.
    SoundOff {
        /// Whether the microphone was off before sound was disabled.
        mic_was_off: bool,
    },
}

impl From<sdk::LocalAudio> for FfiLocalAudio {
    fn from(value: sdk::LocalAudio) -> Self {
        match value {
            sdk::LocalAudio::Live => Self::Live,
            sdk::LocalAudio::MicOff => Self::MicOff,
            sdk::LocalAudio::SoundOff { mic_was_off } => Self::SoundOff { mic_was_off },
        }
    }
}

impl From<FfiLocalAudio> for sdk::LocalAudio {
    fn from(value: FfiLocalAudio) -> Self {
        match value {
            FfiLocalAudio::Live => Self::Live,
            FfiLocalAudio::MicOff => Self::MicOff,
            FfiLocalAudio::SoundOff { mic_was_off } => Self::SoundOff { mic_was_off },
        }
    }
}

/// Voice activity and push-to-talk settings, clamped by the SDK when applied.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiInputSettings {
    /// How the open microphone sends.
    pub mode: FfiInputMode,
    /// Whether the engine's speech detector decides what is sent.
    pub automatic_sensitivity: bool,
    /// Manual threshold in `dBov`, -80 through 0.
    pub sensitivity_dbov: i8,
    /// Delay after the last push-to-talk source releases, in milliseconds.
    pub release_delay_ms: u16,
}

impl From<sdk::InputSettings> for FfiInputSettings {
    fn from(value: sdk::InputSettings) -> Self {
        Self {
            mode: value.mode.into(),
            automatic_sensitivity: value.automatic_sensitivity,
            sensitivity_dbov: value.sensitivity_dbov,
            release_delay_ms: value.release_delay_ms,
        }
    }
}

impl TryFrom<FfiInputSettings> for sdk::InputSettings {
    type Error = FfiError;
    fn try_from(value: FfiInputSettings) -> Result<Self, Self::Error> {
        Ok(Self {
            mode: value.mode.try_into()?,
            automatic_sensitivity: value.automatic_sensitivity,
            sensitivity_dbov: value.sensitivity_dbov,
            release_delay_ms: value.release_delay_ms,
        })
    }
}

/// Arrival settings; the SDK remains the owner of mute restoration and gain limits.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiCallSettings {
    /// Microphone and sound intent.
    pub audio: FfiLocalAudio,
    /// Whether to publish the camera.
    pub camera_on: bool,
    /// Requested camera direction.
    pub camera_facing: FfiCameraFacing,
    /// Microphone gain, in percent (100 is unchanged).
    pub input_volume_percent: u16,
    /// Call playback gain, in percent (100 is unchanged).
    pub output_volume_percent: u16,
    /// Remove speaker echo from the microphone.
    pub echo_cancellation: bool,
    /// Reduce steady microphone noise.
    pub noise_suppression: bool,
    /// Suppression strength when enabled.
    pub noise_suppression_level: FfiNoiseSuppressionLevel,
    /// Transmission mode and sensitivity.
    pub input: FfiInputSettings,
}

impl From<sdk::CallSettings> for FfiCallSettings {
    fn from(value: sdk::CallSettings) -> Self {
        Self {
            audio: value.audio.into(),
            camera_on: value.camera_on,
            camera_facing: value.camera_facing.into(),
            input_volume_percent: value.volumes.input_percent,
            output_volume_percent: value.volumes.output_percent,
            echo_cancellation: value.processing.echo_cancellation,
            noise_suppression: value.processing.noise_suppression,
            noise_suppression_level: value.processing.noise_suppression_level.into(),
            input: value.input.into(),
        }
    }
}

impl TryFrom<FfiCallSettings> for sdk::CallSettings {
    type Error = FfiError;
    fn try_from(value: FfiCallSettings) -> Result<Self, Self::Error> {
        Ok(Self {
            audio: value.audio.into(),
            camera_on: value.camera_on,
            camera_facing: value.camera_facing.into(),
            volumes: sdk::LocalVolumes::new(
                value.input_volume_percent,
                value.output_volume_percent,
            ),
            processing: sdk::AudioProcessing {
                echo_cancellation: value.echo_cancellation,
                noise_suppression: value.noise_suppression,
                noise_suppression_level: value.noise_suppression_level.into(),
            },
            input: value.input.try_into()?,
        })
    }
}

/// The SDK's current arrival defaults.
#[uniffi::export]
#[must_use]
pub fn default_call_settings() -> FfiCallSettings {
    sdk::CallSettings::default().into()
}
