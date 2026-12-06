//! Session-owned call control, voice reducer, media port and client-wide single-call lease.
//! `GStreamer`, UI projections and video rendering live outside `papo-sdk`.

pub(crate) mod attempt;
pub(crate) mod camera;
mod connection_quality;
pub(crate) mod controls;
pub(crate) mod coordinator;
pub(crate) mod errors;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_media;
pub(crate) mod fifo;
pub(crate) mod gateway_events;
pub(crate) mod handle;
mod input;
pub(crate) mod lease;
pub(crate) mod lifecycle;
pub(crate) mod local_audio;
pub(crate) mod media_messages;
pub(crate) mod media_port;
pub(crate) mod media_reports;
pub(crate) mod media_status;
pub(crate) mod mic_gate;
pub(crate) mod model;
pub(crate) mod processing;
mod publishing;
mod push_to_talk;
pub(crate) mod reducer;
pub(crate) mod reducer_routes;
pub(crate) mod screen;
mod screen_share;
pub(crate) mod snapshots;
pub(crate) mod startup;
pub(crate) mod subscriptions;
mod switch;
mod transmission;
pub(crate) mod volumes;

#[cfg(test)]
mod camera_tests;
#[cfg(test)]
mod coordinator_tests;
#[cfg(test)]
mod device_tests;
#[cfg(test)]
mod finding_tests;
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod local_audio_tests;
#[cfg(test)]
mod media_messages_tests;
#[cfg(test)]
mod push_to_talk_tests;
#[cfg(test)]
mod reducer_tests;
#[cfg(test)]
mod regression_tests;
#[cfg(test)]
mod round_trip_tests;
#[cfg(test)]
mod screen_audio_tests;
#[cfg(test)]
mod screen_tests;

pub use connection_quality::{ConnectionMetrics, ConnectionQuality};
pub use errors::{
    VoiceErrorCode, VoiceErrorDisposition, classify_voice_error, is_fatal_voice_code,
};
pub use handle::{CallHandle, Calls};
pub use input::{
    InputMode, InputSettings, MAX_RELEASE_DELAY_MS, MIN_SENSITIVITY_DBOV, MicGate, MicTransmission,
    Sends,
};
pub use media_port::{
    AudioRoute, CameraFailure, CaptureState, IceServerConfig, InitialMediaSettings,
    MEDIA_REPORT_CHANNEL_CAPACITY, MediaCommand, MediaEngineFactory, MediaFatalError, MediaLease,
    MediaLeaseError, MediaReport, MediaReportKind, MediaReportSink, MediaReportSinkError,
    MediaStartError, MediaStartFuture, MediaTransportState, MediaWarning, VideoDestination,
    VideoDestinationId, VideoRouteFence, VideoSlotBinding,
};
pub use model::{
    AudioDeviceKind, AudioProcessing, AudioSource, AudioTarget, CallAttemptId, CallConfig,
    CallEndReason, CallError, CallParticipant, CallPhase, CallSettings, CallSnapshot, CallWarning,
    CameraFacing, FallbackReason, LocalAudio, LocalVolumes, MAX_LOCAL_VOLUME_PERCENT,
    MAX_PLAYBACK_GAIN_PERCENT, NoiseSuppressionLevel, ParticipantPlayback, PlaybackSettings,
    RoomMember, RoomsSnapshot, SpeakingState, VideoBinding, VideoCodec, VideoKind, VideoTarget,
    VoiceDeviceState, VoiceRoom,
};
pub use publishing::Publishing;
pub use push_to_talk::PushToTalkSource;
pub use screen_share::{ScreenShareEnd, ScreenSource, ScreenTransmission};
pub use subscriptions::SCREEN_AUDIO_SLOTS;
pub use transmission::{CameraTransmission, SendAdaptation};

#[cfg(any(test, feature = "test-support"))]
pub use fake_media::{
    FakeMediaFactory, FakeMediaLeaseHandle, FakeStartBehavior, FakeVideoDestination,
};

pub(crate) use coordinator::SessionCalls;
pub(crate) use fifo::{QueuedVoiceCommand, VoiceCommandReceiver};
pub(crate) use lease::ClientCallLease;
pub use lease::{ActiveCallLease, CallEnding, ClientCallStatus};

use crate::{Generation, session::SessionInner};
use papo_api::gateway::{Event, KnownEvent};

/// Returns true for voice-only gateway events that bypass the reconcile journal and `session.events`.
#[must_use]
pub(crate) fn is_voice_only_event(event: &Event) -> bool {
    matches!(
        event,
        Event::Known(
            KnownEvent::VoiceJoined(_)
                | KnownEvent::VoiceAnswer(_)
                | KnownEvent::VoiceOffer(_)
                | KnownEvent::VoiceICECandidate(_)
                | KnownEvent::VoiceStateUpdate(_)
                | KnownEvent::VoiceLeave(_)
                | KnownEvent::ActiveSpeakerUpdate(_)
                | KnownEvent::VoiceAudioRoutes(_)
                | KnownEvent::VoiceVideoRoutes(_)
        )
    )
}

/// Applies an incoming gateway event once, in socket order, straight from the receive path.
pub(crate) fn receive_gateway_event(
    session: &SessionInner,
    generation: Generation,
    event: &Event,
    runtime: &tokio::runtime::Handle,
) {
    session.calls.on_gateway_event(generation, event, runtime);
}
