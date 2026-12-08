//! Typed shared call projections. Native immutable views feed shared presentation helpers directly.
use crate::{
    call_errors::{FfiCallEndReason, FfiCallPhase},
    call_settings::FfiCallSettings,
    call_snapshot::{FfiPlaybackSettings, FfiVoiceDeviceState},
    call_status::{
        FfiCaptureState, FfiConnectionQuality, FfiMediaTransportState, FfiMicTransmission,
        FfiVideoCodec,
    },
    call_video::{FfiCameraTransmission, FfiScreenTransmission, FfiSpeakingState, FfiVideoKind},
    call_warnings::FfiCallWarning,
    identity::FfiAccountId,
};
use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiVoiceCapability {
    Allowed,
    Denied,
    NotVoiceChannel,
    Unknown,
}
impl From<ui::VoiceCapability> for FfiVoiceCapability {
    fn from(v: ui::VoiceCapability) -> Self {
        match v {
            ui::VoiceCapability::Allowed => Self::Allowed,
            ui::VoiceCapability::Denied => Self::Denied,
            ui::VoiceCapability::NotVoiceChannel => Self::NotVoiceChannel,
            _ => Self::Unknown,
        }
    }
}
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiParticipantVideoBinding {
    pub track_id: String,
    pub kind: FfiVideoKind,
    pub destination_id: Option<u64>,
}
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiCallParticipantItem {
    pub account: FfiAccountId,
    pub attempt: u64,
    pub user_id: String,
    pub username: Option<String>,
    pub nickname: Option<String>,
    pub avatar_format: Option<String>,
    pub device: Option<FfiVoiceDeviceState>,
    pub speaking: FfiSpeakingState,
    pub microphone_playback: FfiPlaybackSettings,
    pub screen_playback: FfiPlaybackSettings,
    pub video_tracks: Vec<FfiParticipantVideoBinding>,
}
impl From<&ui::CallParticipantItem> for FfiCallParticipantItem {
    fn from(v: &ui::CallParticipantItem) -> Self {
        Self {
            account: v.key.account.into(),
            attempt: v.key.attempt.raw(),
            user_id: v.user.to_string(),
            username: v.username.clone(),
            nickname: v.nickname.clone(),
            avatar_format: v.avatar_format.clone(),
            device: v.device.map(Into::into),
            speaking: v.speaking.into(),
            microphone_playback: v.playback.microphone.into(),
            screen_playback: v.playback.screen.into(),
            video_tracks: v
                .video_tracks
                .iter()
                .map(|track| FfiParticipantVideoBinding {
                    track_id: track.track_id.clone(),
                    kind: track.kind.into(),
                    destination_id: track.destination_id.map(sdk::VideoDestinationId::raw),
                })
                .collect(),
        }
    }
}
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiRoomParticipantItem {
    pub user_id: String,
    pub username: Option<String>,
    pub nickname: Option<String>,
    pub avatar_format: Option<String>,
    pub device: Option<FfiVoiceDeviceState>,
    pub speaking: FfiSpeakingState,
}
impl From<&ui::RoomParticipantItem> for FfiRoomParticipantItem {
    fn from(v: &ui::RoomParticipantItem) -> Self {
        Self {
            user_id: v.user.to_string(),
            username: v.username.clone(),
            nickname: v.nickname.clone(),
            avatar_format: v.avatar_format.clone(),
            device: v.device.map(Into::into),
            speaking: v.speaking.into(),
        }
    }
}
/// Native room view, reusable by Talkers without reconstructing speaker facts in Kotlin.
#[derive(uniffi::Object)]
pub struct FfiVoiceRoomView {
    pub(crate) inner: ui::VoiceRoomView,
}
#[uniffi::export]
impl FfiVoiceRoomView {
    pub fn channel_id(&self) -> String {
        self.inner.channel.to_string()
    }
    pub fn participants(&self) -> Vec<FfiRoomParticipantItem> {
        self.inner.participants.iter().map(Into::into).collect()
    }
}
/// Complete shared active-call view, including participant identity and real native state.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiActiveCallData {
    pub version: u64,
    pub account: FfiAccountId,
    pub generation: u64,
    pub attempt: u64,
    pub channel_id: String,
    pub phase: FfiCallPhase,
    pub video_codec: Option<FfiVideoCodec>,
    pub settings: FfiCallSettings,
    pub microphone_capture: FfiCaptureState,
    pub microphone_transmission: FfiMicTransmission,
    pub camera_capture: FfiCaptureState,
    pub local_preview: Option<u64>,
    pub transport: FfiMediaTransportState,
    pub round_trip_ms: Option<u32>,
    pub connection_quality: Option<FfiConnectionQuality>,
    pub camera_transmission: Option<FfiCameraTransmission>,
    pub screen_share: Option<FfiScreenTransmission>,
    pub warnings: Vec<FfiCallWarning>,
    pub participants: Vec<FfiCallParticipantItem>,
    pub audio_routes_known: bool,
    pub host_audio_focus: bool,
}
impl From<&ui::ActiveCallView> for FfiActiveCallData {
    fn from(v: &ui::ActiveCallView) -> Self {
        Self {
            version: v.version,
            account: v.account.into(),
            generation: v.generation.get(),
            attempt: v.attempt.raw(),
            channel_id: v.channel.to_string(),
            phase: v.phase.into(),
            video_codec: v.video_codec.map(Into::into),
            settings: v.settings.into(),
            microphone_capture: v.mic_capture.into(),
            microphone_transmission: v.mic_transmission.into(),
            camera_capture: v.camera_capture.into(),
            local_preview: v.local_preview.map(sdk::VideoDestinationId::raw),
            transport: v.transport.into(),
            round_trip_ms: v.round_trip_ms,
            connection_quality: v.connection_quality.map(Into::into),
            camera_transmission: v.camera_transmission.map(Into::into),
            screen_share: v.screen_share.map(Into::into),
            warnings: v.warnings.iter().copied().map(Into::into).collect(),
            participants: v.participants.iter().map(Into::into).collect(),
            audio_routes_known: v.audio_routes_known,
            host_audio_focus: v.host_audio_focus,
        }
    }
}
/// Immutable active projection used by Talkers and Spotlight; no forgeable attempt constructor.
#[derive(uniffi::Object)]
pub struct FfiActiveCallView {
    pub(crate) inner: ui::ActiveCallView,
}
#[uniffi::export]
impl FfiActiveCallView {
    pub fn data(&self) -> FfiActiveCallData {
        (&self.inner).into()
    }
}
#[derive(Clone, uniffi::Record)]
pub struct FfiVoiceAccess {
    pub channel_id: String,
    pub capability: FfiVoiceCapability,
}
#[derive(Clone, uniffi::Record)]
pub struct FfiCallView {
    pub generation: u64,
    pub active: Option<Arc<FfiActiveCallView>>,
    pub rooms: Vec<Arc<FfiVoiceRoomView>>,
    pub voice_access: Vec<FfiVoiceAccess>,
}
impl From<ui::CallView> for FfiCallView {
    fn from(v: ui::CallView) -> Self {
        Self {
            generation: v.generation.get(),
            active: v.active.map(|inner| Arc::new(FfiActiveCallView { inner })),
            rooms: v
                .rooms
                .into_values()
                .map(|inner| Arc::new(FfiVoiceRoomView { inner }))
                .collect(),
            voice_access: v
                .voice_access
                .into_iter()
                .map(|(channel, capability)| FfiVoiceAccess {
                    channel_id: channel.to_string(),
                    capability: capability.into(),
                })
                .collect(),
        }
    }
}
#[derive(Clone, uniffi::Enum)]
pub enum FfiClientCallView {
    None,
    Active {
        call: Arc<FfiActiveCallView>,
    },
    Ended {
        account: FfiAccountId,
        attempt: u64,
        channel_id: String,
        reason: FfiCallEndReason,
    },
    Unrecognized,
}
impl From<Option<ui::ClientCall>> for FfiClientCallView {
    fn from(v: Option<ui::ClientCall>) -> Self {
        match v {
            None => Self::None,
            Some(ui::ClientCall::Active(inner)) => Self::Active {
                call: Arc::new(FfiActiveCallView { inner }),
            },
            Some(ui::ClientCall::Ended(v)) => Self::Ended {
                account: v.account.into(),
                attempt: v.attempt.raw(),
                channel_id: v.channel.to_string(),
                reason: v.reason.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
