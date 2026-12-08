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
/// Shared permission result for joining a channel as a voice participant.
pub enum FfiVoiceCapability {
    /// The current channel permissions permit connecting to voice.
    Allowed,
    /// The current channel permissions deny connecting to voice.
    Denied,
    /// The resolved channel is not a voice channel.
    NotVoiceChannel,
    /// The current projection lacks enough facts to determine access.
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
/// One native video route as observed in the shared participant projection.
pub struct FfiParticipantVideoBinding {
    /// Signaling track identity scoped to the current call attempt.
    pub track_id: String,
    /// Camera or screen video.
    pub kind: FfiVideoKind,
    /// Opaque bound native destination identity, when a view is attached.
    pub destination_id: Option<u64>,
}
#[derive(Clone, Debug, uniffi::Record)]
/// One participant in the active call, keyed by account, attempt and user.
pub struct FfiCallParticipantItem {
    /// Account that owns this exact call participant key.
    pub account: FfiAccountId,
    /// Call-attempt identity; compare together with the account.
    pub attempt: u64,
    /// Participant UUID.
    pub user_id: String,
    /// Resolved username when available.
    pub username: Option<String>,
    /// Resolved server nickname when available.
    pub nickname: Option<String>,
    /// Known avatar representation format when present.
    pub avatar_format: Option<String>,
    /// Backend-confirmed device publication facts when known.
    pub device: Option<FfiVoiceDeviceState>,
    /// Shared speaking state, including recent-speaker retention.
    pub speaking: FfiSpeakingState,
    /// Local gain and mute settings for microphone audio.
    pub microphone_playback: FfiPlaybackSettings,
    /// Independent local gain and mute settings for shared screen audio.
    pub screen_playback: FfiPlaybackSettings,
    /// Signaled video tracks and their current native destination bindings.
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
/// One participant visible in a room projection without owning a call lease.
pub struct FfiRoomParticipantItem {
    /// Participant UUID.
    pub user_id: String,
    /// Resolved username when available.
    pub username: Option<String>,
    /// Resolved server nickname when available.
    pub nickname: Option<String>,
    /// Known avatar representation format when present.
    pub avatar_format: Option<String>,
    /// Backend-confirmed device publication facts when known.
    pub device: Option<FfiVoiceDeviceState>,
    /// Shared speaking state, including recent-speaker retention.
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
/// Native room view, reusable by the shared talker model without reconstructing speaker facts.
#[derive(uniffi::Object)]
pub struct FfiVoiceRoomView {
    pub(crate) inner: ui::VoiceRoomView,
}
#[uniffi::export]
impl FfiVoiceRoomView {
    /// Voice-channel UUID represented by this immutable room image.
    #[must_use]
    pub fn channel_id(&self) -> String {
        self.inner.channel.to_string()
    }
    /// Return participant facts from this same immutable room image.
    pub fn participants(&self) -> Vec<FfiRoomParticipantItem> {
        self.inner.participants.iter().map(Into::into).collect()
    }
}
/// Complete shared active-call view, including participant identity and real native state.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiActiveCallData {
    /// Monotonic SDK version of this coherent attempt snapshot.
    pub version: u64,
    /// Account owning the active call lease.
    pub account: FfiAccountId,
    /// Connection generation associated with the call snapshot.
    pub generation: u64,
    /// Exact call-attempt identity; never infer it from the channel alone.
    pub attempt: u64,
    /// Voice-channel UUID joined by this attempt.
    pub channel_id: String,
    /// Coordinator phase, including a terminal end reason.
    pub phase: FfiCallPhase,
    /// Negotiated video codec when signaling has selected one.
    pub video_codec: Option<FfiVideoCodec>,
    /// Current shared call settings, including user intent.
    pub settings: FfiCallSettings,
    /// Actual native microphone acquisition state.
    pub microphone_capture: FfiCaptureState,
    /// Actual microphone transmission state, distinct from capture and mute intent.
    pub microphone_transmission: FfiMicTransmission,
    /// Actual native camera acquisition state.
    pub camera_capture: FfiCaptureState,
    /// Opaque destination identity of the local preview, when attached.
    pub local_preview: Option<u64>,
    /// Actual native media transport state.
    pub transport: FfiMediaTransportState,
    /// Latest measured transport round-trip time in milliseconds.
    pub round_trip_ms: Option<u32>,
    /// Shared quality assessment when transport measurements exist.
    pub connection_quality: Option<FfiConnectionQuality>,
    /// Actual camera publication state when available.
    pub camera_transmission: Option<FfiCameraTransmission>,
    /// Actual screen publication state, including its independent audio state.
    pub screen_share: Option<FfiScreenTransmission>,
    /// Typed warnings reported by the SDK and native media owner.
    pub warnings: Vec<FfiCallWarning>,
    /// Participants from this same coherent call image.
    pub participants: Vec<FfiCallParticipantItem>,
    /// Whether this native host can report audio route selection.
    pub audio_routes_known: bool,
    /// Whether audio focus is managed by the native platform host.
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
/// Immutable active projection used by shared talker and spotlight models; attempt identity is captured.
#[derive(uniffi::Object)]
pub struct FfiActiveCallView {
    pub(crate) inner: ui::ActiveCallView,
}
#[uniffi::export]
impl FfiActiveCallView {
    /// Copy typed presentation facts from this immutable shared call image.
    #[must_use]
    pub fn data(&self) -> FfiActiveCallData {
        (&self.inner).into()
    }
}
#[derive(Clone, uniffi::Record)]
/// Voice-connection permission for one channel in a shared call image.
pub struct FfiVoiceAccess {
    /// Channel UUID.
    pub channel_id: String,
    /// Shared resolved permission or its explicit unknown state.
    pub capability: FfiVoiceCapability,
}
#[derive(Clone, uniffi::Record)]
/// Coherent exact-session call, room-presence and voice-access projection.
pub struct FfiCallView {
    /// Connection generation from which this image was assembled.
    pub generation: u64,
    /// Active call image for this session, when it owns the client lease.
    pub active: Option<Arc<FfiActiveCallView>>,
    /// Known room images, each retaining its own immutable participant facts.
    pub rooms: Vec<Arc<FfiVoiceRoomView>>,
    /// Per-channel voice permission facts from the same projection.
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
/// Cross-account presentation of the one client-owned call lease.
pub enum FfiClientCallView {
    /// The client has no active call or retained terminal image.
    None,
    /// The client owns this exact active attempt.
    Active {
        /// Immutable shared image of the active attempt.
        call: Arc<FfiActiveCallView>,
    },
    /// The most recent attempt has ended with a typed terminal reason.
    Ended {
        /// Account that owned the ended attempt.
        account: FfiAccountId,
        /// Identity of the ended attempt.
        attempt: u64,
        /// Channel UUID of the ended attempt.
        channel_id: String,
        /// SDK terminal reason for this exact attempt.
        reason: FfiCallEndReason,
    },
    /// A future SDK value that this binding cannot interpret.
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
