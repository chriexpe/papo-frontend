//! Foreign call snapshots preserve attempt identity and the SDK's independent native facts.

use crate::{
    call_errors::FfiCallPhase,
    call_settings::FfiCallSettings,
    call_status::{
        FfiCaptureState, FfiConnectionQuality, FfiMediaTransportState, FfiMicTransmission,
        FfiSendAdaptation, FfiVideoCodec,
    },
    call_video::{
        FfiAudioSource, FfiCameraTransmission, FfiScreenTransmission, FfiSpeakingState,
        FfiVideoKind,
    },
    call_warnings::FfiCallWarning,
    identity::FfiAccountId,
};
use papo_sdk_ui::sdk;

/// Server-reported device facts; absent device state stays absent after cold presence.
#[derive(Clone, Debug, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Microphone mute and camera, screen and screen-audio publication are independent backend facts."
)]
pub struct FfiVoiceDeviceState {
    /// Microphone muted on the backend.
    pub muted: bool,
    /// Camera publication confirmed by the backend.
    pub camera_on: bool,
    /// Screen publication confirmed by the backend.
    pub screen_sharing: bool,
    /// Independent screen audio confirmed by the backend.
    pub screen_audio: bool,
}

impl From<sdk::VoiceDeviceState> for FfiVoiceDeviceState {
    fn from(value: sdk::VoiceDeviceState) -> Self {
        Self {
            muted: value.muted,
            camera_on: value.camera_on,
            screen_sharing: value.screen_sharing,
            screen_audio: value.screen_audio,
        }
    }
}

/// Local receiver gain and mute, independent of the participant's own mute.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPlaybackSettings {
    /// Receiver gain in percent, 0 through 200.
    pub gain_percent: u16,
    /// Receiver-only mute.
    pub muted: bool,
}
impl From<sdk::PlaybackSettings> for FfiPlaybackSettings {
    fn from(value: sdk::PlaybackSettings) -> Self {
        Self {
            gain_percent: value.gain_percent,
            muted: value.muted,
        }
    }
}

/// One participant in an exact attempt; its enclosing snapshot carries account and attempt.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiCallParticipant {
    /// Backend user UUID.
    pub user_id: String,
    /// Known device facts; never inferred for cold members.
    pub device: Option<FfiVoiceDeviceState>,
    /// Backend active-speaker evidence.
    pub speaking: FfiSpeakingState,
    /// Receiver microphone gain and mute.
    pub microphone_playback: FfiPlaybackSettings,
    /// Receiver screen-audio gain and mute.
    pub screen_playback: FfiPlaybackSettings,
}
impl From<sdk::CallParticipant> for FfiCallParticipant {
    fn from(value: sdk::CallParticipant) -> Self {
        Self {
            user_id: value.user.to_string(),
            device: value.device.map(Into::into),
            speaking: value.speaking.into(),
            microphone_playback: value.playback.microphone.into(),
            screen_playback: value.playback.screen.into(),
        }
    }
}

/// Backend-driven audio route; attribution is never reconstructed in Kotlin.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiAudioRoute {
    /// SFU receive track identity.
    pub track_id: String,
    /// Publisher UUID.
    pub user_id: String,
    /// Microphone or independent screen audio.
    pub source: FfiAudioSource,
}

/// Backend-driven remote video route and its opaque native destination.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiVideoBinding {
    /// SFU receive track identity.
    pub track_id: String,
    /// Publisher UUID.
    pub user_id: String,
    /// Camera or screen.
    pub kind: FfiVideoKind,
    /// Native destination identity, if bound and route-fenced.
    pub destination_id: Option<u64>,
}
impl From<sdk::VideoBinding> for FfiVideoBinding {
    fn from(value: sdk::VideoBinding) -> Self {
        Self {
            track_id: value.track_id,
            user_id: value.participant.to_string(),
            kind: value.kind.into(),
            destination_id: value.destination_id.map(sdk::VideoDestinationId::raw),
        }
    }
}

/// Transport measurements retain missing values rather than guessing a healthy connection.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiConnectionMetrics {
    /// Round trip in milliseconds.
    pub round_trip_ms: Option<u32>,
    /// Sent voice packet loss in thousandths.
    pub sent_loss_permille: Option<u16>,
    /// Received voice packet loss in thousandths.
    pub received_loss_permille: Option<u16>,
    /// Received jitter in milliseconds.
    pub received_jitter_ms: Option<u32>,
    /// Actual send bitrate in bits per second.
    pub sent_bps: Option<u32>,
    /// Estimated uplink capacity in bits per second.
    pub estimate_bps: Option<u32>,
}
impl From<sdk::ConnectionMetrics> for FfiConnectionMetrics {
    fn from(value: sdk::ConnectionMetrics) -> Self {
        Self {
            round_trip_ms: value.round_trip_ms,
            sent_loss_permille: value.sent_loss_permille,
            received_loss_permille: value.received_loss_permille,
            received_jitter_ms: value.received_jitter_ms,
            sent_bps: value.sent_bps,
            estimate_bps: value.estimate_bps,
        }
    }
}

/// Atomic SDK state for one call attempt, with intent separate from actual capture and sending.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiCallSnapshot {
    /// Monotonic publication within this attempt.
    pub version: u64,
    /// Exact account identity.
    pub account: FfiAccountId,
    /// Connection generation that admitted the attempt.
    pub generation: u64,
    /// Exact call attempt.
    pub attempt: u64,
    /// Voice channel UUID.
    pub channel_id: String,
    /// Lifecycle, including a typed end reason.
    pub phase: FfiCallPhase,
    /// Negotiated room codec, once known.
    pub video_codec: Option<FfiVideoCodec>,
    /// Desired settings.
    pub settings: FfiCallSettings,
    /// Actual microphone device state.
    pub microphone_capture: FfiCaptureState,
    /// Actual microphone transmission state.
    pub microphone_transmission: FfiMicTransmission,
    /// Actual camera device state.
    pub camera_capture: FfiCaptureState,
    /// Opaque native preview destination identity.
    pub local_preview: Option<u64>,
    /// `WebRTC` transport state.
    pub transport: FfiMediaTransportState,
    /// Measured round trip in milliseconds.
    pub round_trip_ms: Option<u32>,
    /// Latest measured transport window.
    pub connection_metrics: Option<FfiConnectionMetrics>,
    /// SDK-classified connection quality.
    pub connection_quality: Option<FfiConnectionQuality>,
    /// Whether native send-rate adaptation is active.
    pub send_adaptation: Option<FfiSendAdaptation>,
    /// Camera publication state, absent while off.
    pub camera_transmission: Option<FfiCameraTransmission>,
    /// Screen publication state, absent while off.
    pub screen_share: Option<FfiScreenTransmission>,
    /// Typed nonfatal warnings.
    pub warnings: Vec<FfiCallWarning>,
    /// Participants in backend identity order.
    pub participants: Vec<FfiCallParticipant>,
    /// Whether backend audio-route evidence exists.
    pub audio_routes_known: bool,
    /// Source-aware audio routes.
    pub audio_routes: Vec<FfiAudioRoute>,
    /// Route-fenced video bindings.
    pub video_bindings: Vec<FfiVideoBinding>,
    /// Platform audio-focus ownership reported to the SDK.
    pub host_audio_focus: bool,
}
impl From<sdk::CallSnapshot> for FfiCallSnapshot {
    fn from(value: sdk::CallSnapshot) -> Self {
        Self {
            version: value.version,
            account: value.account.into(),
            generation: value.generation.get(),
            attempt: value.attempt.raw(),
            channel_id: value.channel.to_string(),
            phase: value.phase.into(),
            video_codec: value.video_codec.map(Into::into),
            settings: value.settings.into(),
            microphone_capture: value.mic_capture.into(),
            microphone_transmission: value.mic_transmission.into(),
            camera_capture: value.camera_capture.into(),
            local_preview: value.local_preview.map(sdk::VideoDestinationId::raw),
            transport: value.transport.into(),
            round_trip_ms: value.round_trip_ms,
            connection_metrics: value.connection_metrics.map(Into::into),
            connection_quality: value.connection_quality.map(Into::into),
            send_adaptation: value.send_adaptation.map(Into::into),
            camera_transmission: value.camera_transmission.map(Into::into),
            screen_share: value.screen_share.map(Into::into),
            warnings: value.warnings.into_iter().map(Into::into).collect(),
            participants: value.participants.into_iter().map(Into::into).collect(),
            audio_routes_known: value.audio_routes_known,
            audio_routes: value
                .audio_routes
                .into_iter()
                .map(|(track_id, target)| FfiAudioRoute {
                    track_id,
                    user_id: target.user.to_string(),
                    source: target.source.into(),
                })
                .collect(),
            video_bindings: value.video_bindings.into_iter().map(Into::into).collect(),
            host_audio_focus: value.host_audio_focus,
        }
    }
}
