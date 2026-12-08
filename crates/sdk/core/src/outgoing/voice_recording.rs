//! Recording a voice message: what a client starts, stops or cancels, and its one result, an
//! ordinary audio attachment staged in the account's outgoing staging, ready for the draft.
//!
//! Owns the lifecycle and its fences: a recording belongs to the account and conversation it
//! started in, and everything it reports carries that identity; one runs at a time per client
//! (there is one microphone); none starts while a call may hold the microphone, and a call that
//! starts takes the microphone back, ending the recording with what it has. Capture and
//! encoding are the injected recorder's (`port.rs`; `papo-call` on the desktop). The encoded
//! stream goes straight into staging (`stream.rs`), so a recording never has a file of its own
//! and staging's temporary files, ceiling and collection cover it; once complete it is a
//! [`StagedAttachment`] like any attached file, which the client puts in the draft.
//!
//! The backend has no voice-message marker or stored peaks (B-028): a recording is sent as the
//! audio file it is, named as the web client names its recordings (`audio_…`), which every
//! client classifies as audio (B-029).

#[cfg(feature = "test-support")]
mod fake;
mod lifecycle;
mod name;
mod port;
mod stream;

#[cfg(feature = "test-support")]
pub use fake::{
    FakeRecording, FakeVoiceRecorder, SinkEnding, SinkProbe, StartGate, recording_sink,
};
pub use port::{
    RecorderEnd, RecorderFailure, RecorderLease, RecorderRefusal, RecorderSettings,
    RecordingAbandoned, RecordingSink, VoiceRecorder,
};

use super::{ClientError, OutgoingError, OutgoingService, StagedAttachment, Uuid};
use crate::AccountId;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

/// The smallest budget a recording starts with: a few seconds of voice beyond the margin kept
/// for its last bytes.
const MIN_BUDGET_BYTES: u64 = 2 * stream::FINISH_MARGIN_BYTES;

/// How many level readings a recording keeps for the client's live display: a minute of them,
/// enough for bars across a wide window (each state copies these 600 bytes).
pub const RECORDING_LEVELS: usize = 600;

/// A recording's identity for this run. Never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RecordingId(u64);

impl RecordingId {
    /// Stable process-local identity for a recording's UI and native host lifetime.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// What the client asks a recording to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceRecordingRequest {
    /// The local wall-clock time it starts at, for its name; the client owns the clock and the
    /// time zone.
    pub started_local: chrono::NaiveDateTime,
    /// The most bytes it may take: what the draft's message has left under the attachment
    /// limits. Clamped to [`super::MAX_ATTACHMENT_BYTES`]; the recording ends, kept, before it
    /// would pass it.
    pub max_bytes: u64,
    /// The microphone's settings for calls that a recording uses too.
    pub settings: RecorderSettings,
}

/// Where a recording stands. Every state but the last three can change.
#[derive(Clone, Debug)]
pub enum RecordingState {
    /// The microphone is opening.
    Starting,
    /// Recording.
    Recording {
        /// Audio recorded so far, from the encoded media.
        elapsed_ms: u64,
        /// The latest level readings in dBov, oldest first, at most [`RECORDING_LEVELS`]; −127
        /// where nothing was measured.
        levels: Arc<[i8]>,
    },
    /// Stopped: the recorder is writing its last bytes.
    Finishing {
        /// Audio recorded until it stopped.
        elapsed_ms: u64,
    },
    /// Done and staged.
    Completed(CompletedRecording),
    /// Ended without a recording to keep.
    Discarded(DiscardReason),
    /// Couldn't record; nothing is kept.
    Failed(RecordingFailure),
}

impl RecordingState {
    /// Whether the recording has ended: nothing will change any more.
    #[must_use]
    pub const fn is_over(&self) -> bool {
        matches!(
            self,
            Self::Completed(_) | Self::Discarded(_) | Self::Failed(_)
        )
    }
}

/// A finished recording, staged in its account's outgoing staging.
#[derive(Clone, Debug)]
pub struct CompletedRecording {
    /// The Ogg Opus file. Pinned while a handle lives; put it in the draft
    /// ([`super::OutgoingAttachment::from_staged`]) to keep it, as any staged file.
    pub staged: StagedAttachment,
    /// The name it is sent under: `audio_20261203_141502.ogg`.
    pub name: String,
    /// Its length, from the encoded media.
    pub duration_ms: u64,
    /// Why it ended.
    pub ended: RecordingEnd,
}

/// Why a kept recording ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecordingEnd {
    /// The client stopped it.
    Stopped,
    /// It reached its budget.
    LimitReached,
    /// A call took the microphone.
    MicrophoneTaken,
}

/// Why a recording ended with nothing kept, by no fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiscardReason {
    /// The client cancelled it, or dropped every handle.
    Cancelled,
    /// It held no audio.
    Empty,
    /// Its account closed (removed, signed out) or the client shut down.
    Closed,
}

/// Why a recording failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecordingFailure {
    /// No microphone could be opened.
    MicrophoneUnavailable,
    /// Something else holds the microphone: a microphone test, or a call's capture.
    MicrophoneBusy,
    /// The microphone failed or went away while recording.
    DeviceFailed,
    /// This platform can't encode a recording.
    Unsupported,
    /// The recording couldn't be encoded or written to staging.
    Lost,
}

/// Why a recording didn't start.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RecordingError {
    /// This client has no recorder.
    #[error("no voice recorder")]
    Unavailable,
    /// A call is under way, or its media still holds the devices.
    #[error("a call holds the microphone")]
    InCall,
    /// Another recording runs on this client.
    #[error("a recording is already under way")]
    AlreadyRecording,
    /// The draft's message has no room left for a recording.
    #[error("no room for a recording")]
    NoRoom,
    /// The account or client is closed, or signed out.
    #[error(transparent)]
    Outgoing(#[from] OutgoingError),
}

/// A running recording. Clone it freely; dropping every clone before it ends cancels it.
#[derive(Clone)]
pub struct VoiceRecording {
    id: RecordingId,
    account: AccountId,
    channel: Uuid,
    state: watch::Receiver<RecordingState>,
    control: Arc<Control>,
}

impl std::fmt::Debug for VoiceRecording {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceRecording")
            .field("id", &self.id)
            .field("channel", &self.channel)
            .finish_non_exhaustive()
    }
}

/// The client's requests to a running recording. The lifecycle holds the same notifier and
/// token, never this, so dropping every handle cancels.
struct Control {
    stop: Arc<Notify>,
    cancel: CancellationToken,
}

impl Drop for Control {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl VoiceRecording {
    /// This recording's identity, on every result it gives.
    #[must_use]
    pub const fn id(&self) -> RecordingId {
        self.id
    }

    /// The account it records for.
    #[must_use]
    pub const fn account(&self) -> AccountId {
        self.account
    }

    /// The conversation it was started in, whose draft its result belongs to.
    #[must_use]
    pub const fn channel(&self) -> Uuid {
        self.channel
    }

    /// Watches its state; the last one stays once it is over.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<RecordingState> {
        self.state.clone()
    }

    /// Its state now.
    #[must_use]
    pub fn state(&self) -> RecordingState {
        self.state.borrow().clone()
    }

    /// Stops and keeps it: the microphone closes, the last audio is written, and it becomes
    /// [`RecordingState::Completed`]. Does nothing once it is over.
    pub fn stop(&self) {
        self.control.stop.notify_one();
    }

    /// Discards it: the microphone closes and nothing is kept. Does nothing once it is over.
    pub fn cancel(&self) {
        self.control.cancel.cancel();
    }
}

/// The client's one recording at a time.
#[derive(Default)]
pub(crate) struct RecordingSlot {
    busy: AtomicBool,
    next_id: AtomicU64,
}

/// The slot, held while a recording runs.
struct SlotHeld(Arc<crate::client::ClientInner>);

impl Drop for SlotHeld {
    fn drop(&mut self) {
        self.0.voice_recording.busy.store(false, Ordering::Release);
    }
}

impl OutgoingService {
    /// Starts recording a voice message for `channel`'s draft and returns at once. The
    /// microphone opens only on this call; nothing records otherwise.
    ///
    /// # Errors
    /// [`RecordingError::Unavailable`] without a recorder, [`RecordingError::InCall`] while a
    /// call may hold the microphone, [`RecordingError::AlreadyRecording`],
    /// [`RecordingError::NoRoom`] when `max_bytes` leaves no room, or a closed or signed-out
    /// account.
    pub fn record_voice(
        &self,
        channel: Uuid,
        request: VoiceRecordingRequest,
    ) -> Result<VoiceRecording, RecordingError> {
        self.check()?;
        let client = &self.session.client.inner;
        let recorder = client
            .config
            .voice_recorder
            .clone()
            .ok_or(RecordingError::Unavailable)?;
        let budget_bytes = request.max_bytes.min(super::MAX_ATTACHMENT_BYTES);
        if budget_bytes < MIN_BUDGET_BYTES {
            return Err(RecordingError::NoRoom);
        }
        if client.call_lease.holds_devices() {
            return Err(RecordingError::InCall);
        }
        if client.voice_recording.busy.swap(true, Ordering::AcqRel) {
            return Err(RecordingError::AlreadyRecording);
        }
        let held = SlotHeld(Arc::clone(client));
        if self.session.is_closed() {
            return Err(OutgoingError::from(ClientError::Closed).into());
        }
        let id = RecordingId(
            client
                .voice_recording
                .next_id
                .fetch_add(1, Ordering::Relaxed),
        );
        let (state_tx, state) = watch::channel(RecordingState::Starting);
        let control = Arc::new(Control {
            stop: Arc::new(Notify::new()),
            cancel: self.session.inner.root.child_token(),
        });
        lifecycle::spawn(lifecycle::Recording {
            service: self.clone(),
            recorder,
            name: name::recording_name(request.started_local),
            budget_bytes,
            settings: request.settings,
            state: state_tx,
            stop: Arc::clone(&control.stop),
            abandoned: control.cancel.clone(),
            held,
        });
        Ok(VoiceRecording {
            id,
            account: self.session.account(),
            channel,
            state,
            control,
        })
    }
}
