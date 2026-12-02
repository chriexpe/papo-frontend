//! The view-ready shapes of a call and its rooms: participants with their admitted names and
//! video, rooms watched with or without a call, the active call and an account's whole view.
//! Projecting them from the SDK's snapshots is `calls.rs`'s.

use papo_sdk::{
    AccountId, CallAttemptId, CallPhase, CallSettings, CallWarning, CameraTransmission,
    CaptureState, ConnectionQuality, Generation, MediaTransportState, MicTransmission,
    ParticipantPlayback, ScreenTransmission, SpeakingState, Uuid, VideoCodec, VideoDestinationId,
    VideoKind, VoiceDeviceState,
};
use std::collections::BTreeMap;

use super::VoiceCapability;

/// Stable identity key for one participant inside a specific call attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CallParticipantKey {
    /// Owning account.
    pub account: AccountId,
    /// Call attempt identity.
    pub attempt: CallAttemptId,
    /// Backend user identity.
    pub user: Uuid,
}

/// One active video route attached to its publishing participant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParticipantVideoBinding {
    /// SFU track identifier (`papo-video-N`).
    pub track_id: String,
    /// Camera or screen share.
    pub kind: VideoKind,
    /// First RTP sequence number for this occupant when the slot was reused.
    pub first_seq: Option<u16>,
    /// Currently attached host video destination identity, if bound.
    pub destination_id: Option<VideoDestinationId>,
}

/// View-ready participant inside an active call, carrying admitted name/avatar and attached video.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallParticipantItem {
    /// Stable `(account, attempt, user)` key.
    pub key: CallParticipantKey,
    /// Backend user identity.
    pub user: Uuid,
    /// Admitted username from `ResourceSnapshot`.
    pub username: Option<String>,
    /// Admitted nickname from `ResourceSnapshot`.
    pub nickname: Option<String>,
    /// Admitted profile avatar format, if the profile was loaded.
    pub avatar_format: Option<String>,
    /// Known server-reported mute/camera/screen state (`None` only when cold).
    pub device: Option<VoiceDeviceState>,
    /// Server-driven active-speaker state; unaffected by local playback gain or mute.
    pub speaking: SpeakingState,
    /// Independent local receiver playback gain (`0..=200`) and mute, per audio source.
    pub playback: ParticipantPlayback,
    /// Video tracks belonging to this participant; video always stays attached to its participant.
    pub video_tracks: Vec<ParticipantVideoBinding>,
}

/// View-ready occupant of an observed voice room (watched with or without an active call).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomParticipantItem {
    /// Backend user identity.
    pub user: Uuid,
    /// Admitted username from `ResourceSnapshot`.
    pub username: Option<String>,
    /// Admitted nickname from `ResourceSnapshot`.
    pub nickname: Option<String>,
    /// Admitted profile avatar format, if the profile was loaded.
    pub avatar_format: Option<String>,
    /// Device state; `None` for cold presence (`presence_sync.user_voice`).
    pub device: Option<VoiceDeviceState>,
    /// Server-driven active-speaker state (`Unknown` before speaker data arrives).
    pub speaking: SpeakingState,
}

/// View-ready occupancy of one admitted voice channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceRoomView {
    /// Voice channel identity.
    pub channel: Uuid,
    /// Occupants sorted by user UUID with admitted names and avatars.
    pub participants: Vec<RoomParticipantItem>,
}

/// View-ready projection of the session's active call attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveCallView {
    /// Monotonic publication version for this attempt.
    pub version: u64,
    /// Account owning this attempt.
    pub account: AccountId,
    /// Connection generation owning this attempt.
    pub generation: Generation,
    /// Unique attempt identifier.
    pub attempt: CallAttemptId,
    /// Active voice channel identity.
    pub channel: Uuid,
    /// Active call phase (`Preparing` → `Joining` → `Joined` → `Connected`); terminal `Ended`
    /// transitions are observed on `CallHandle::subscribe()` when `CallView::active` clears to `None`.
    pub phase: CallPhase,
    /// Room video codec announced by `voice_joined`.
    pub video_codec: Option<VideoCodec>,
    /// Desired local mute, camera and facing settings.
    pub settings: CallSettings,
    /// Actual local microphone capture state.
    pub mic_capture: CaptureState,
    /// Whether the microphone is sent now: off, waiting for push to talk, or sending. Push to
    /// talk keeps the device open (`mic_capture`) while nothing is sent.
    pub mic_transmission: MicTransmission,
    /// Actual local camera capture state: open while the camera is published or previewed.
    pub camera_capture: CaptureState,
    /// The host destination showing the local camera, if one is bound.
    pub local_preview: Option<VideoDestinationId>,
    /// WebRTC transport state.
    pub transport: MediaTransportState,
    /// The connection's last measured round trip to the server, in milliseconds, while
    /// connected ("Lumen · 32 ms").
    pub round_trip_ms: Option<u32>,
    /// How the connection is doing while connected: Weak is "Weak connection". `None` while not
    /// connected (Reconnecting is `transport`'s) or not yet judged.
    pub connection_quality: Option<ConnectionQuality>,
    /// Whether your camera, while on, is starting (not yet received by the server), sent, or
    /// suspended for bandwidth (still on, capture open); `None` while it is off.
    pub camera_transmission: Option<CameraTransmission>,
    /// Whether your screen, while you share it, is starting (not yet received by the server),
    /// sent, or suspended for bandwidth; `None` while you share nothing.
    pub screen_share: Option<ScreenTransmission>,
    /// Non-fatal warnings.
    pub warnings: Vec<CallWarning>,
    /// Joined participants with admitted names, avatars, speaking state and attached video bindings.
    pub participants: Vec<CallParticipantItem>,
    /// Whether `voice_audio_routes` has been received for this peer.
    pub audio_routes_known: bool,
    /// Informative host audio focus state.
    pub host_audio_focus: bool,
}

/// Atomic view of one account's active call and admitted voice rooms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallView {
    /// Connection generation owning this projection.
    pub generation: Generation,
    /// Active call projection, if any.
    pub active: Option<ActiveCallView>,
    /// Non-empty visible voice rooms filtered by admitted `connect_voice`.
    pub rooms: BTreeMap<Uuid, VoiceRoomView>,
    /// Whether this account may join each voice channel it can see, live: it changes with the
    /// admitted permissions. A channel absent from the map is not a known voice channel now:
    /// offline or reconciling (`Unknown`), deleted (`Denied`), or not a voice channel.
    pub voice_access: BTreeMap<Uuid, VoiceCapability>,
}
