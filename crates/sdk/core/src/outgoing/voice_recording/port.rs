//! The recorder a platform injects (`ClientConfig::voice_recorder`; `papo-call` on the desktop)
//! and what it hands its output to. Pure Rust: no `GStreamer`, no client UI types.
//!
//! A recorder opens the microphone, encodes Ogg Opus and gives the SDK the encoded bytes as they
//! are made, through a [`RecordingSink`]. The SDK streams them straight into the account's
//! outgoing staging (`stream.rs`), so the recorder never owns a file; when and why a recording
//! ends is the lifecycle's (`lifecycle.rs`).

use super::stream::{Delivery, WrittenBytes};
use std::sync::{Arc, mpsc::SyncSender};
use tokio::sync::mpsc;

/// The platform's voice recorder. One recording runs at a time per client; the SDK never asks
/// for a second while one runs.
pub trait VoiceRecorder: Send + Sync {
    /// Opens the microphone chosen for calls and starts encoding into `sink`. May block while the
    /// device opens; the SDK calls it off its async workers.
    ///
    /// The output is one Ogg Opus stream with no metadata beyond the encoder's own: no device,
    /// system or location tags.
    ///
    /// # Errors
    /// Why nothing started; the sink is dropped unused.
    fn record(
        &self,
        settings: RecorderSettings,
        sink: RecordingSink,
    ) -> Result<Box<dyn RecorderLease>, RecorderRefusal>;
}

/// A running recording, as its recorder holds it. Dropping it abandons the recording: the
/// microphone closes at once and nothing more need reach the sink.
pub trait RecorderLease: Send {
    /// Stops capturing now and finishes what was recorded: the recorder writes the last encoded
    /// bytes, then calls [`RecordingSink::finish`]. The microphone closes before that.
    fn stop(&self);
}

/// What a recording is made with, from the client's microphone settings for calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecorderSettings {
    /// The input volume, 0–200 %.
    pub input_volume_percent: u16,
    /// Noise suppression, where the recorder can run it. A recording has no call sound to
    /// cancel, so echo cancellation never applies, and nothing gates what is recorded (no push
    /// to talk, voice activity or release delay).
    pub noise_suppression: bool,
    /// How aggressively noise suppression runs when enabled.
    pub noise_suppression_level: crate::NoiseSuppressionLevel,
}

/// Why a recorder couldn't start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecorderRefusal {
    /// No microphone could be opened.
    MicrophoneUnavailable,
    /// Something else holds the microphone: a call's, or a microphone test's, capture.
    MicrophoneBusy,
    /// This platform can't encode the recording (an element or codec missing).
    Unsupported,
}

/// How a recording that ended cleanly ended, as the recorder saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecorderEnd {
    /// [`RecorderLease::stop`] was called.
    Stopped,
    /// A call opened the microphone, and the recording let it go and finished.
    MicrophoneTaken,
}

/// Why a running recording failed; what it had recorded is discarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecorderFailure {
    /// The microphone failed or went away while recording.
    DeviceFailed,
    /// Encoding failed.
    EncoderFailed,
}

/// One reading for the client's live display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    pub recorded_ms: u64,
    pub level_dbov: Option<i8>,
}

/// Where a recorder delivers: encoded bytes in order, progress readings, and how it ended.
/// Dropping it without [`Self::finish`] or [`Self::fail`] fails the recording.
pub struct RecordingSink {
    pub(super) chunks: SyncSender<Delivery>,
    pub(super) progress: mpsc::Sender<Progress>,
    pub(super) written: Arc<WrittenBytes>,
}

/// The SDK no longer wants the recording (it was cancelled, or its account closed): stop and
/// let the microphone go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the recording was abandoned")]
pub struct RecordingAbandoned;

impl std::fmt::Debug for RecordingSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordingSink").finish_non_exhaustive()
    }
}

impl RecordingSink {
    /// Hands over the next encoded bytes. Blocks while the SDK's bounded buffer is full, which
    /// happens only while storage lags.
    ///
    /// # Errors
    /// [`RecordingAbandoned`] once the SDK stopped reading.
    pub fn write(&self, bytes: Vec<u8>) -> Result<(), RecordingAbandoned> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.written.add(bytes.len() as u64);
        self.chunks
            .send(Delivery::Bytes(bytes))
            .map_err(|_| RecordingAbandoned)
    }

    /// How much audio is recorded so far, from the encoded media, in milliseconds, and the
    /// latest level in dBov (0 at overload, −127 silent; none while nothing is measured). Never
    /// blocks: a reading the client hasn't taken yet may be dropped.
    pub fn progress(&self, recorded_ms: u64, level_dbov: Option<i8>) {
        // Full: the lifecycle is behind and the next reading carries on. Closed: it ended.
        let _ = self.progress.try_send(Progress {
            recorded_ms,
            level_dbov,
        });
    }

    /// Everything was written and the stream is complete; `recorded_ms` is its length, from the
    /// encoded media. A recording with no audio is discarded.
    pub fn finish(self, recorded_ms: u64, end: RecorderEnd) {
        let _ = self.chunks.send(Delivery::Finished { recorded_ms, end });
    }

    /// The recording failed; what was written is discarded.
    pub fn fail(self, failure: RecorderFailure) {
        let _ = self.chunks.send(Delivery::Failed(failure));
    }
}
