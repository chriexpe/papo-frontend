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
    /// Local Gregorian calendar year.
    pub year: i32,
    /// Local calendar month, from one through twelve.
    pub month: u32,
    /// Day of the local calendar month; validated together with year and month.
    pub day: u32,
    /// Local hour from zero through 23.
    pub hour: u32,
    /// Local minute from zero through 59.
    pub minute: u32,
    /// Local second from zero through 59.
    pub second: u32,
}
/// Input settings shared with the native SDK recorder.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiRecorderSettings {
    /// Microphone input gain in percent, validated by the SDK recorder.
    pub input_volume_percent: u16,
    /// Whether native microphone noise suppression is enabled.
    pub noise_suppression: bool,
    /// Shared suppression strength, independent of the enabled flag.
    pub noise_suppression_level: FfiNoiseSuppressionLevel,
}
/// Complete SDK recording admission request.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiRecordingRequest {
    /// Host local time used only to name the finished recording.
    pub started_local: FfiLocalDateTime,
    /// Remaining attachment byte budget; the SDK also applies its attachment ceiling.
    pub max_bytes: u64,
    /// Microphone gain and noise-suppression settings for this recording.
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
    /// The client has no native recorder port.
    Unavailable,
    #[error("a call holds the microphone")]
    /// A call owns or is still releasing the microphone lease.
    InCall,
    #[error("another recording is active")]
    /// Another recording currently owns the client recording lease.
    AlreadyRecording,
    #[error("no attachment budget remains")]
    /// The message has no attachment budget left for a recording.
    NoRoom,
    #[error("recording admission failed")]
    /// Shared outgoing admission or storage rejected the recording.
    Outgoing {
        /// Original typed outgoing admission failure.
        reason: FfiOutgoingError,
    },
    #[error("invalid recording request")]
    /// The foreign date, channel identity or capability is invalid.
    Boundary {
        /// Original typed boundary validation or lifecycle failure.
        reason: FfiError,
    },
    #[error("unrecognized recording error")]
    /// A future SDK value that this binding cannot interpret.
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
                reason: cause.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
impl From<FfiError> for FfiRecordingError {
    fn from(cause: FfiError) -> Self {
        Self::Boundary { reason: cause }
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
    /// Process-local identity of this exact recording.
    ///
    /// # Errors
    /// Returns closed after this foreign recording owner is released.
    pub fn id(&self) -> Result<u64, FfiError> {
        Ok(self.capture()?.id().raw())
    }
    /// Account that owns this recording and its staged output.
    ///
    /// # Errors
    /// Returns closed after this foreign recording owner is released.
    pub fn account(&self) -> Result<FfiAccountId, FfiError> {
        Ok(self.capture()?.account().into())
    }
    /// Conversation UUID associated with this recording.
    ///
    /// # Errors
    /// Returns closed after this foreign recording owner is released.
    pub fn channel_id(&self) -> Result<String, FfiError> {
        Ok(self.capture()?.channel().to_string())
    }
    /// Read the current native progress or terminal recording result.
    ///
    /// # Errors
    /// Returns closed after this foreign recording owner is released.
    pub fn state(&self) -> Result<FfiRecordingState, FfiError> {
        Ok(self.capture()?.state().into())
    }
    /// Observe the current state and later changes without owning the recording lifetime.
    ///
    /// # Errors
    /// Returns closed after this foreign recording owner is released.
    pub fn subscribe(&self) -> Result<Arc<FfiRecordingSubscription>, FfiError> {
        Ok(Arc::new(FfiRecordingSubscription {
            stream: Watch::new(self.capture()?.subscribe()),
        }))
    }
    /// Request finalization and keep any valid recorded audio; completion is reported in state.
    ///
    /// # Errors
    /// Returns closed after this foreign recording owner is released.
    pub fn stop(&self) -> Result<(), FfiError> {
        self.capture()?.stop();
        Ok(())
    }
    /// Request discard of this recording; no finished attachment is retained.
    ///
    /// # Errors
    /// Returns closed after this foreign recording owner is released.
    pub fn cancel(&self) -> Result<(), FfiError> {
        self.capture()?.cancel();
        Ok(())
    }
    /// Release this recording owner; the last native owner cancels unfinished work.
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
    /// Return the atomic initial image and later recording changes; absent means closed.
    ///
    /// # Errors
    /// Returns busy if another pull is pending; observation cancellation does not stop the
    /// recording.
    pub async fn next(&self) -> Result<Option<FfiRecordingState>, FfiError> {
        Ok(self.stream.next().await?.map(Into::into))
    }
    /// Release the weak recording observer and wake a pending pull.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiSession {
    /// Start one account-bound recording through shared SDK microphone and byte-budget
    /// arbitration.
    ///
    /// # Errors
    /// Preserves unavailable, in-call, already-recording, budget and outgoing refusals; invalid
    /// channel or local date returns a boundary error.
    pub fn record_voice(
        &self,
        channel_id: &str,
        request: FfiRecordingRequest,
    ) -> Result<Arc<FfiRecording>, FfiRecordingError> {
        let native = self
            .inner
            .outgoing()
            .record_voice(parse_uuid(channel_id)?, request.try_into()?)?;
        Ok(Arc::new(FfiRecording {
            inner: Mutex::new(Some(native)),
        }))
    }
}
