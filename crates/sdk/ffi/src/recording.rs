//! Recording control holds one exact account/conversation recording; the SDK owns arbitration.
use crate::{
    call_settings::FfiNoiseSuppressionLevel,
    error::FfiError,
    identity::{FfiAccountId, parse_uuid},
    outgoing_errors::FfiOutgoingError,
    recording_state::FfiRecordingState,
    session::FfiSession,
    subscription::Watch,
};
use papo_sdk_ui::sdk;
use std::sync::{Arc, Mutex};

/// The host's local wall clock, used only for the recorded attachment's displayed filename.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiLocalDateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}
/// Input settings shared with the native SDK recorder.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiRecorderSettings {
    pub input_volume_percent: u16,
    pub noise_suppression: bool,
    pub noise_suppression_level: FfiNoiseSuppressionLevel,
}
/// Complete SDK recording admission request.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiRecordingRequest {
    pub started_local: FfiLocalDateTime,
    pub max_bytes: u64,
    pub settings: FfiRecorderSettings,
}
impl TryFrom<FfiRecordingRequest> for sdk::VoiceRecordingRequest {
    type Error = FfiError;
    fn try_from(v: FfiRecordingRequest) -> Result<Self, Self::Error> {
        let local = v.started_local;
        let started_local = chrono::NaiveDate::from_ymd_opt(local.year, local.month, local.day)
            .and_then(|date| date.and_hms_opt(local.hour, local.minute, local.second))
            .ok_or(FfiError::InvalidInput)?;
        Ok(Self {
            started_local,
            max_bytes: v.max_bytes,
            settings: sdk::RecorderSettings {
                input_volume_percent: v.settings.input_volume_percent,
                noise_suppression: v.settings.noise_suppression,
                noise_suppression_level: v.settings.noise_suppression_level.into(),
            },
        })
    }
}
/// Why the SDK refused to start recording.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiRecordingError {
    #[error("voice recorder unavailable")]
    Unavailable,
    #[error("a call holds the microphone")]
    InCall,
    #[error("another recording is active")]
    AlreadyRecording,
    #[error("no attachment budget remains")]
    NoRoom,
    #[error("recording admission failed")]
    Outgoing { cause: FfiOutgoingError },
    #[error("invalid recording request")]
    Boundary { cause: FfiError },
    #[error("unrecognized recording error")]
    Unrecognized,
}
impl From<sdk::RecordingError> for FfiRecordingError {
    fn from(v: sdk::RecordingError) -> Self {
        match v {
            sdk::RecordingError::Unavailable => Self::Unavailable,
            sdk::RecordingError::InCall => Self::InCall,
            sdk::RecordingError::AlreadyRecording => Self::AlreadyRecording,
            sdk::RecordingError::NoRoom => Self::NoRoom,
            sdk::RecordingError::Outgoing(cause) => Self::Outgoing {
                cause: cause.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
impl From<FfiError> for FfiRecordingError {
    fn from(cause: FfiError) -> Self {
        Self::Boundary { cause }
    }
}
/// The native recording capability. Releasing its last owner cancels an unfinished recording.
#[derive(uniffi::Object)]
pub struct FfiRecording {
    inner: Mutex<Option<sdk::VoiceRecording>>,
}
impl FfiRecording {
    fn capture(&self) -> Result<sdk::VoiceRecording, FfiError> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .ok_or(FfiError::Closed)
    }
}
#[uniffi::export]
impl FfiRecording {
    pub fn id(&self) -> Result<u64, FfiError> {
        Ok(self.capture()?.id().raw())
    }
    pub fn account(&self) -> Result<FfiAccountId, FfiError> {
        Ok(self.capture()?.account().into())
    }
    pub fn channel_id(&self) -> Result<String, FfiError> {
        Ok(self.capture()?.channel().to_string())
    }
    pub fn state(&self) -> Result<FfiRecordingState, FfiError> {
        Ok(self.capture()?.state().into())
    }
    pub fn subscribe(&self) -> Result<Arc<FfiRecordingSubscription>, FfiError> {
        Ok(Arc::new(FfiRecordingSubscription {
            stream: Watch::new(self.capture()?.subscribe()),
        }))
    }
    pub fn stop(&self) -> Result<(), FfiError> {
        self.capture()?.stop();
        Ok(())
    }
    pub fn cancel(&self) -> Result<(), FfiError> {
        self.capture()?.cancel();
        Ok(())
    }
    pub fn release(&self) {
        let held = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(held);
    }
}
/// Weak recording-state observation, cancelled independently of recording stop/cancel.
#[derive(uniffi::Object)]
pub struct FfiRecordingSubscription {
    stream: Watch<sdk::RecordingState>,
}
#[uniffi::export]
impl FfiRecordingSubscription {
    pub async fn next(&self) -> Result<Option<FfiRecordingState>, FfiError> {
        Ok(self.stream.next().await?.map(Into::into))
    }
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiSession {
    pub fn record_voice(
        &self,
        channel_id: String,
        request: FfiRecordingRequest,
    ) -> Result<Arc<FfiRecording>, FfiRecordingError> {
        let native = self
            .inner
            .outgoing()
            .record_voice(parse_uuid(&channel_id)?, request.try_into()?)?;
        Ok(Arc::new(FfiRecording {
            inner: Mutex::new(Some(native)),
        }))
    }
}
