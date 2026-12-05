//! What the media engine says about its own state, outside any one report: the transport,
//! each capture, warnings and failures. The messages that carry them are `media_messages.rs`.

/// WebRTC media transport state reported by the engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum MediaTransportState {
    /// Peer connection not yet negotiating.
    #[default]
    New,
    /// ICE/DTLS connecting.
    Connecting,
    /// Media transport connected.
    Connected,
    /// Temporarily disconnected; may recover.
    Disconnected,
    /// Permanently failed.
    Failed,
    /// Closed.
    Closed,
}

/// Actual device capture state, independent of desired mute/camera intent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CaptureState {
    /// Device is intentionally stopped or not opened.
    #[default]
    Inactive,
    /// Device is actively capturing.
    Active,
    /// Device could not be opened or was lost.
    Unavailable,
}

/// Non-fatal warnings reported by the media engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MediaWarning {
    /// Microphone could not be opened; listen-only mode.
    MicrophoneUnavailable,
    /// Hardware codec unavailable; using software fallback.
    CodecFallback,
    /// ICE temporarily disconnected.
    IceDisconnected,
    /// Echo cancellation or noise suppression was asked for but failed; the microphone goes on
    /// without them for the rest of the call.
    AudioProcessingUnavailable,
    /// Automatic speech detection failed and fell back to continuous transmission for the rest of
    /// the call.
    SpeechDetectionUnavailable,
}

/// Why the camera could not be opened, or stopped. Audio is never affected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum CameraFailure {
    /// There is no camera, or it could not be opened or kept running.
    Unavailable,
    /// The camera is there, but another application holds it.
    Busy,
}

/// Fatal media engine failures that terminate the call attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MediaFatalError {
    /// The server's room video codec is not supported by this engine.
    UnsupportedCodec,
    /// SDP negotiation failed unrecoverably.
    NegotiationFailed,
    /// ICE/DTLS transport failed permanently.
    TransportFailed,
    /// Fatal audio/media pipeline error.
    DeviceError,
    /// Unexpected internal media engine failure.
    Internal,
}
