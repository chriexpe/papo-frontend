//! Redacted command and report messages exchanged across the pure-Rust media port. The states
//! they carry are `media_status.rs`'s; traits, lease factories and bounded report sinks live in
//! `media_port.rs`.

use std::{fmt, sync::Arc};

use super::{
    connection_quality::ConnectionMetrics,
    input::MicGate,
    media_port::{AudioRoute, VideoDestination, VideoSlotBinding},
    media_status::{
        CameraFailure, CaptureState, MediaFatalError, MediaTransportState, MediaWarning,
    },
    model::{
        AudioDeviceKind, AudioProcessing, AudioTarget, CallAttemptId, CameraFacing, FallbackReason,
        LocalVolumes, PlaybackSettings, VideoCodec,
    },
    publishing::Publishing,
    screen_share::{ScreenShareEnd, ScreenSource, ScreenTransmission},
    transmission::{CameraTransmission, SendAdaptation},
};

/// Commands sent from the session call coordinator to the active `MediaLease`.
///
/// `Debug` redacts SDP and ICE candidate strings.
#[derive(Clone)]
#[non_exhaustive]
pub enum MediaCommand {
    /// Room codec learned from `voice_joined`; begins initial SDP offer generation.
    StartNegotiation {
        /// Room video codec announced by the SFU.
        video_codec: VideoCodec,
    },
    /// Remote SDP answer from the SFU.
    RemoteAnswer {
        /// SDP payload (redacted in `Debug`).
        sdp: String,
    },
    /// Remote SDP offer from a server-initiated renegotiation.
    RemoteOffer {
        /// SDP payload (redacted in `Debug`).
        sdp: String,
    },
    /// Remote trickle ICE candidate from the SFU.
    RemoteIceCandidate {
        /// Candidate string (redacted in `Debug`).
        candidate: String,
        /// Optional SDP media identifier.
        sdp_mid: Option<String>,
        /// Optional SDP m-line index.
        sdp_mline_index: Option<i64>,
    },
    /// Update desired microphone mute state.
    SetMuted {
        /// Whether local microphone should be muted.
        muted: bool,
    },
    /// Mute or unmute the call's received sound (sound off). Other sounds are unaffected.
    SetSoundOff {
        /// Whether the call's output is muted.
        off: bool,
    },
    /// The device choice or the list of devices changed. The engine reopens a microphone or
    /// speaker only if what it should use differs from what is open; a muted microphone stays
    /// closed. The choice itself belongs to the engine's host, never to the SDK. It carries no
    /// state, so an engine keeps at most one queued: a burst of changes must not fill its queue.
    DevicesChanged,
    /// Set the input volume (microphone gain) and output volume (the call's sound as a whole).
    SetVolumes {
        /// Both volumes, in percent.
        volumes: LocalVolumes,
    },
    /// Turn echo cancellation and noise suppression on or off. An engine that can't run them
    /// ignores it.
    SetAudioProcessing {
        /// Both switches.
        processing: AudioProcessing,
    },
    /// What of the open microphone is sent (push to talk, a manual sensitivity). The device is
    /// `SetMuted`'s and stays as it is. Apply it at once, ahead of any command still waiting:
    /// a gate that closes late sends what the person meant to keep.
    SetMicGate(MicGate),
    /// Update desired camera publication state.
    SetCamera {
        /// Whether local camera should publish.
        on: bool,
        /// Numbers this request, increasing within the attempt; the engine's initial settings
        /// are request `0`. A [`MediaReportKind::CameraFailed`] names the request it stopped, so
        /// a failure of an earlier request never turns off a later one. A camera that failed
        /// is opened again only for a new request.
        request: u64,
    },
    /// Whether the server announces this peer's camera (its `camera_on`), sent on each change.
    /// The server announces a publication only once its packets reached it, and withdraws it
    /// when an offer stops the camera, so `true` is the server's confirmation that the
    /// publication the engine made is received.
    CameraAnnounced {
        /// The server's `camera_on` for this peer now.
        announced: bool,
    },
    /// Shares `source` (`Some`), replacing any screen shared before, or stops sharing (`None`).
    /// The engine publishes it once negotiation allows, and lets go of a source it no longer
    /// shares; it never captures another one.
    SetScreenShare {
        /// The host's screen, or `None` to stop.
        source: Option<Arc<dyn ScreenSource>>,
        /// Numbers this request, increasing within the attempt, from `1`. A
        /// [`MediaReportKind::ScreenShareEnded`] names the request it ended, so the end of an
        /// earlier share never stops a later one.
        request: u64,
    },
    /// Whether the server announces this peer's shared screen (its `screen_sharing`), sent on
    /// each change: `true` is the server's confirmation that the share is received.
    ScreenAnnounced {
        /// The server's `screen_sharing` for this peer now.
        announced: bool,
    },
    /// Update desired camera facing direction.
    SetCameraFacing {
        /// Front or back camera.
        facing: CameraFacing,
    },
    /// Show the camera to the person themselves (`Some`), or stop (`None`). Frames come from
    /// the capture that publication uses, never from the server. While a preview is set the
    /// camera stays open, published or not; with neither, it is closed. A replaced or cleared
    /// destination gets no more frames; the coordinator revokes it.
    SetLocalPreview {
        /// The host destination, or `None` to stop.
        destination: Option<Arc<dyn VideoDestination>>,
    },
    /// Update local receiver gain and mute for one remote audio track identity.
    SetPlayback {
        /// Remote user and audio source.
        target: AudioTarget,
        /// Independent local gain (`0..=200`) and mute.
        playback: PlaybackSettings,
    },
    /// Replace active SFU audio routes (slot to user and source).
    SetAudioRoutes {
        /// Revision from `voice_audio_routes`. A departure can remove routes at the same revision.
        revision: u64,
        /// Full replacement snapshot of active audio routes.
        routes: Vec<AudioRoute>,
    },
    /// Replace active SFU video slot assignments and host destinations.
    SetVideoSlotPlan {
        /// Monotonic per-attempt slot-plan revision incremented on every backend video-route
        /// update, departed-member cleanup, and local destination bind/unbind.
        revision: u64,
        /// Full replacement snapshot of active video slot bindings.
        slots: Vec<VideoSlotBinding>,
    },
}

impl fmt::Debug for MediaCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StartNegotiation { video_codec } => f
                .debug_struct("StartNegotiation")
                .field("video_codec", video_codec)
                .finish(),
            Self::RemoteAnswer { .. } => f
                .debug_struct("RemoteAnswer")
                .field("sdp", &"<redacted>")
                .finish(),
            Self::RemoteOffer { .. } => f
                .debug_struct("RemoteOffer")
                .field("sdp", &"<redacted>")
                .finish(),
            Self::RemoteIceCandidate {
                sdp_mid,
                sdp_mline_index,
                ..
            } => f
                .debug_struct("RemoteIceCandidate")
                .field("candidate", &"<redacted>")
                .field("sdp_mid", sdp_mid)
                .field("sdp_mline_index", sdp_mline_index)
                .finish(),
            Self::SetMuted { muted } => f.debug_struct("SetMuted").field("muted", muted).finish(),
            Self::SetSoundOff { off } => f.debug_struct("SetSoundOff").field("off", off).finish(),
            Self::DevicesChanged => f.write_str("DevicesChanged"),
            Self::SetVolumes { volumes } => f
                .debug_struct("SetVolumes")
                .field("volumes", volumes)
                .finish(),
            Self::SetAudioProcessing { processing } => f
                .debug_struct("SetAudioProcessing")
                .field("processing", processing)
                .finish(),
            Self::SetMicGate(gate) => f.debug_tuple("SetMicGate").field(gate).finish(),
            Self::SetCamera { on, request } => f
                .debug_struct("SetCamera")
                .field("on", on)
                .field("request", request)
                .finish(),
            Self::CameraAnnounced { announced } => f
                .debug_struct("CameraAnnounced")
                .field("announced", announced)
                .finish(),
            Self::SetScreenShare { source, request } => f
                .debug_struct("SetScreenShare")
                .field("source", &source.is_some())
                .field("request", request)
                .finish(),
            Self::ScreenAnnounced { announced } => f
                .debug_struct("ScreenAnnounced")
                .field("announced", announced)
                .finish(),
            Self::SetCameraFacing { facing } => f
                .debug_struct("SetCameraFacing")
                .field("facing", facing)
                .finish(),
            Self::SetLocalPreview { destination } => f
                .debug_struct("SetLocalPreview")
                .field(
                    "destination_id",
                    &destination.as_ref().map(|destination| destination.id()),
                )
                .finish(),
            Self::SetPlayback { target, playback } => f
                .debug_struct("SetPlayback")
                .field("target", target)
                .field("playback", playback)
                .finish(),
            Self::SetAudioRoutes { revision, routes } => f
                .debug_struct("SetAudioRoutes")
                .field("revision", revision)
                .field("routes", routes)
                .finish(),
            Self::SetVideoSlotPlan { revision, slots } => f
                .debug_struct("SetVideoSlotPlan")
                .field("revision", revision)
                .field("slots", slots)
                .finish(),
        }
    }
}

/// Attempt-tagged report emitted by the media engine to the session coordinator.
#[derive(Clone)]
pub struct MediaReport {
    /// Call attempt that produced this report.
    pub attempt: CallAttemptId,
    /// Typed report payload.
    pub kind: MediaReportKind,
}

impl fmt::Debug for MediaReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaReport")
            .field("attempt", &self.attempt)
            .field("kind", &self.kind)
            .finish()
    }
}

/// Payload of a `MediaReport`; `Debug` redacts SDP and ICE candidates.
#[derive(Clone)]
#[non_exhaustive]
pub enum MediaReportKind {
    /// Local SDP offer to transmit via `voice_offer`.
    LocalOffer {
        /// SDP offer (redacted in `Debug`).
        sdp: String,
        /// What the offer sends: the server must hear it before the offer.
        publishing: Publishing,
    },
    /// Local SDP answer to transmit via `voice_answer`.
    LocalAnswer {
        /// SDP answer (redacted in `Debug`).
        sdp: String,
    },
    /// Local trickle ICE candidate to transmit via `voice_ice_candidate`.
    LocalIceCandidate {
        /// Candidate payload (redacted in `Debug`).
        candidate: String,
        /// Optional SDP media identifier.
        sdp_mid: Option<String>,
        /// Optional SDP m-line index.
        sdp_mline_index: Option<i64>,
    },
    /// WebRTC transport state change.
    TransportState(MediaTransportState),
    /// Actual local microphone capture state change.
    MicCapture(CaptureState),
    /// Actual local camera capture state change: whether the device is open, for
    /// publication, the local preview or both.
    CameraCapture(CaptureState),
    /// The camera could not be opened, or stopped. Its capture is closed and it is no longer
    /// published; the engine opens it again only for a new [`MediaCommand::SetCamera`]
    /// request, a new facing or a new preview. Audio is unaffected.
    CameraFailed {
        /// Why.
        failure: CameraFailure,
        /// The latest [`MediaCommand::SetCamera`] request the engine had seen.
        request: u64,
    },
    /// Non-fatal media warning.
    Warning(MediaWarning),
    /// Whether, and why, the system default stands in for a chosen device. Reported on each
    /// change; `None` once the chosen device (or no choice) is in use.
    DeviceFallback {
        /// The microphone or the speaker.
        device: AudioDeviceKind,
        /// Why the default stands in, while it does.
        reason: Option<FallbackReason>,
    },
    /// The transport's measured round trip to the server, in whole milliseconds, while it is
    /// connected. Sent when it changes; none before the first measurement.
    RoundTrip {
        /// Round trip in milliseconds, rounded.
        round_trip_ms: u32,
    },
    /// Whether the engine adapts what it sends: `Unavailable` once known, `Active` once the
    /// server's feedback first moved its estimate.
    SendAdaptation(SendAdaptation),
    /// The published camera is starting, being sent, or suspended for bandwidth. Sent on each
    /// change.
    CameraTransmission(CameraTransmission),
    /// The shared screen of request `request` is starting, being sent, or suspended for
    /// bandwidth. Sent on each change while a share is asked for, and anew for each request.
    ScreenTransmission {
        /// How it is sent.
        transmission: ScreenTransmission,
        /// The [`MediaCommand::SetScreenShare`] request it is about: a report about an earlier
        /// share says nothing of a later one.
        request: u64,
    },
    /// The engine stopped sharing the screen of request `request` and let go of its source.
    ScreenShareEnded {
        /// Why.
        end: ScreenShareEnd,
        /// The [`MediaCommand::SetScreenShare`] request that shared it.
        request: u64,
    },
    /// One statistics window's measurements, about every 2 s while the transport is connected.
    /// A window a full queue dropped is gone: the next one follows.
    ConnectionMetrics(ConnectionMetrics),
    /// Fatal media failure ending the call.
    Fatal(MediaFatalError),
    /// Teardown complete: outputs revoked, pipelines `NULL`, workers joined, devices released.
    Drained,
}

impl fmt::Debug for MediaReportKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LocalOffer { publishing, .. } => f
                .debug_struct("LocalOffer")
                .field("sdp", &"<redacted>")
                .field("publishing", publishing)
                .finish(),
            Self::LocalAnswer { .. } => f
                .debug_struct("LocalAnswer")
                .field("sdp", &"<redacted>")
                .finish(),
            Self::LocalIceCandidate {
                sdp_mid,
                sdp_mline_index,
                ..
            } => f
                .debug_struct("LocalIceCandidate")
                .field("candidate", &"<redacted>")
                .field("sdp_mid", sdp_mid)
                .field("sdp_mline_index", sdp_mline_index)
                .finish(),
            Self::TransportState(state) => f.debug_tuple("TransportState").field(state).finish(),
            Self::MicCapture(state) => f.debug_tuple("MicCapture").field(state).finish(),
            Self::CameraCapture(state) => f.debug_tuple("CameraCapture").field(state).finish(),
            Self::CameraFailed { failure, request } => f
                .debug_struct("CameraFailed")
                .field("failure", failure)
                .field("request", request)
                .finish(),
            Self::Warning(warning) => f.debug_tuple("Warning").field(warning).finish(),
            Self::DeviceFallback { device, reason } => f
                .debug_struct("DeviceFallback")
                .field("device", device)
                .field("reason", reason)
                .finish(),
            Self::RoundTrip { round_trip_ms } => f
                .debug_struct("RoundTrip")
                .field("round_trip_ms", round_trip_ms)
                .finish(),
            Self::SendAdaptation(adaptation) => {
                f.debug_tuple("SendAdaptation").field(adaptation).finish()
            }
            Self::CameraTransmission(transmission) => f
                .debug_tuple("CameraTransmission")
                .field(transmission)
                .finish(),
            Self::ScreenTransmission {
                transmission,
                request,
            } => f
                .debug_struct("ScreenTransmission")
                .field("transmission", transmission)
                .field("request", request)
                .finish(),
            Self::ScreenShareEnded { end, request } => f
                .debug_struct("ScreenShareEnded")
                .field("end", end)
                .field("request", request)
                .finish(),
            Self::ConnectionMetrics(metrics) => {
                f.debug_tuple("ConnectionMetrics").field(metrics).finish()
            }
            Self::Fatal(error) => f.debug_tuple("Fatal").field(error).finish(),
            Self::Drained => f.write_str("Drained"),
        }
    }
}
