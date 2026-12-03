//! One recording from start to its one ending, on the client's runtime: the recorder started off
//! the async workers, its stream staged as it comes, the client's stop and cancel, a call taking
//! the microphone, the budget, and a recorder that never finishes. Publishes each state; the
//! last one stays.
//!
//! Endings: kept (`Completed`) when the stream finished with audio, whoever asked it to stop;
//! discarded when cancelled, empty or closed; failed otherwise. The recorder's lease is dropped
//! (closing the microphone) before the ending is published, and the client's one recording slot
//! is free by then too, so a client that reacts by starting another never finds it busy.

use super::{
    CompletedRecording, DiscardReason, RECORDING_LEVELS, RecordingEnd, RecordingFailure,
    RecordingState, SlotHeld,
    port::{RecorderEnd, RecorderFailure, RecorderLease, RecorderRefusal, RecorderSettings},
    stream::{self, Ending},
};
use crate::outgoing::{OutgoingService, StagedAttachment};
use std::{collections::VecDeque, sync::Arc, time::Duration};
use tokio::{
    sync::{Notify, watch},
    time::Instant,
};
use tokio_util::sync::CancellationToken;

/// How long a stopped recorder has to write its last bytes before the recording is given up.
const FINISH_DEADLINE: Duration = Duration::from_secs(5);

/// What a recording is started with.
pub(super) struct Recording {
    pub service: OutgoingService,
    pub recorder: Arc<dyn super::VoiceRecorder>,
    pub name: String,
    pub budget_bytes: u64,
    pub settings: RecorderSettings,
    pub state: watch::Sender<RecordingState>,
    /// The client's Stop.
    pub stop: Arc<Notify>,
    /// The client's Cancel, its last handle dropped, or the session closing.
    pub abandoned: CancellationToken,
    pub held: SlotHeld,
}

/// Runs `recording` to its ending; the session's shutdown waits for it, and it ends promptly
/// once the session closes.
pub(super) fn spawn(recording: Recording) {
    let session = recording.service.session.clone();
    let token = session.inner.tasks.token();
    session.client.inner.runtime.spawn(async move {
        let _token = token;
        let ending = recording.record().await;
        let ending = recording.unless_abandoned(ending);
        let Recording { state, held, .. } = recording;
        drop(held);
        state.send_replace(ending);
    });
}

/// Why the lifecycle asked the recorder to stop, and by when it must have finished.
struct Stopping {
    why: RecordingEnd,
    deadline: Instant,
}

impl Recording {
    async fn record(&self) -> RecordingState {
        let session = &self.service.session;
        // Watched from now on, so a call that starts while the microphone opens still ends it.
        let mut calls = session.client.inner.call_lease.subscribe_status();
        if self.service.ensure().await.is_err() || self.abandoned.is_cancelled() {
            return self.not_kept(None, false);
        }
        let (stream, sink, mut readings, watch) =
            stream::channel(self.budget_bytes, self.abandoned.clone());
        let recorder = Arc::clone(&self.recorder);
        let settings = self.settings;
        let started = tokio::task::spawn_blocking(move || recorder.record(settings, sink)).await;
        let lease = match started {
            Ok(Ok(lease)) => lease,
            // Nothing was staged: the stream was never read.
            Ok(Err(refusal)) => return RecordingState::Failed(refused(refusal)),
            Err(_) => return self.not_kept(None, false),
        };
        if self.abandoned.is_cancelled() {
            release(lease).await;
            return self.not_kept(None, false);
        }
        let mut lease = Some(lease);
        let mut shown = Shown::default();
        self.state.send_replace(shown.recording());
        let mut stopping: Option<Stopping> = None;
        let in_call = calls.borrow_and_update().holder.is_some();
        if in_call || session.client.inner.call_lease.holds_devices() {
            stopping = Some(self.ask_stop(lease.as_deref(), RecordingEnd::MicrophoneTaken, &shown));
        }

        let registry = &session.client.inner.registry;
        let staging = registry.stage_recording(session, stream);
        tokio::pin!(staging);
        let (mut calls_open, mut readings_open) = (true, true);
        let mut overdue = false;
        let staged = loop {
            // Once stopped or abandoned, nothing more is asked of the recorder or shown.
            let asked = stopping.is_some() || lease.is_none();
            let deadline = stopping.as_ref().map(|stopping| stopping.deadline);
            tokio::select! {
                biased;
                staged = &mut staging => break staged,
                () = self.abandoned.cancelled(), if lease.is_some() => {
                    // The stream sees it too and staging drops its copy.
                    if let Some(lease) = lease.take() {
                        release(lease).await;
                    }
                }
                () = sleep_until(deadline), if deadline.is_some() && lease.is_some() => {
                    overdue = true;
                    self.abandoned.cancel();
                    if let Some(lease) = lease.take() {
                        release(lease).await;
                    }
                }
                () = self.stop.notified(), if !asked => {
                    stopping = Some(self.ask_stop(lease.as_deref(), RecordingEnd::Stopped, &shown));
                }
                () = watch.budget_spent.notified(), if !asked => {
                    stopping = Some(self.ask_stop(lease.as_deref(), RecordingEnd::LimitReached, &shown));
                }
                changed = calls.changed(), if calls_open && !asked => match changed {
                    Ok(()) if calls.borrow_and_update().holder.is_some() => {
                        stopping = Some(self.ask_stop(lease.as_deref(), RecordingEnd::MicrophoneTaken, &shown));
                    }
                    Ok(()) => {}
                    Err(_) => calls_open = false,
                },
                reading = readings.recv(), if readings_open && lease.is_some() => match reading {
                    Some(reading) => {
                        shown.read(reading.recorded_ms, reading.level_dbov);
                        if !asked {
                            self.state.send_replace(shown.recording());
                        }
                    }
                    None => readings_open = false,
                },
            }
        };
        if let Some(lease) = lease {
            release(lease).await;
        }
        match (staged, watch.ending()) {
            (Ok(staged), Some(Ending::Finished { recorded_ms, end })) => {
                let ended = match (end, stopping) {
                    (RecorderEnd::MicrophoneTaken, _) => RecordingEnd::MicrophoneTaken,
                    (_, Some(stopping)) => stopping.why,
                    (_, None) => RecordingEnd::Stopped,
                };
                self.completed(staged, recorded_ms, ended)
            }
            (_, ending) => self.not_kept(ending, overdue),
        }
    }

    /// `ending`, unless the recording was cancelled or its session closed while it finished
    /// (as its lease was released, say): then nothing is kept, and the staged file, held by
    /// nothing, is collected. Checked last, just before the ending is published; a cancel after
    /// that does nothing, as for any recording that is over.
    fn unless_abandoned(&self, ending: RecordingState) -> RecordingState {
        let completed = matches!(ending, RecordingState::Completed(_));
        if completed && self.service.session.is_closed() {
            return RecordingState::Discarded(DiscardReason::Closed);
        }
        if completed && self.abandoned.is_cancelled() {
            return RecordingState::Discarded(DiscardReason::Cancelled);
        }
        ending
    }

    /// Asks the recorder to stop, keeping what it has.
    fn ask_stop(
        &self,
        lease: Option<&dyn RecorderLease>,
        why: RecordingEnd,
        shown: &Shown,
    ) -> Stopping {
        if let Some(lease) = lease {
            lease.stop();
        }
        self.state.send_replace(RecordingState::Finishing {
            elapsed_ms: shown.elapsed_ms,
        });
        Stopping {
            why,
            deadline: Instant::now() + FINISH_DEADLINE,
        }
    }

    fn completed(
        &self,
        staged: StagedAttachment,
        duration_ms: u64,
        ended: RecordingEnd,
    ) -> RecordingState {
        RecordingState::Completed(CompletedRecording {
            staged,
            name: self.name.clone(),
            duration_ms,
            ended,
        })
    }

    /// The ending of a recording that kept nothing: what closed or cancelled it comes first,
    /// then what the stream says.
    fn not_kept(&self, ending: Option<Ending>, overdue: bool) -> RecordingState {
        if self.service.session.is_closed() {
            return RecordingState::Discarded(DiscardReason::Closed);
        }
        // A recorder that never wrote its end (slow storage, an encoder that never finished)
        // lost the recording; the microphone itself may be fine.
        if overdue {
            return RecordingState::Failed(RecordingFailure::Lost);
        }
        match ending {
            Some(Ending::Empty) => RecordingState::Discarded(DiscardReason::Empty),
            Some(Ending::Failed(RecorderFailure::DeviceFailed)) => {
                RecordingState::Failed(RecordingFailure::DeviceFailed)
            }
            _ if self.abandoned.is_cancelled() => {
                RecordingState::Discarded(DiscardReason::Cancelled)
            }
            // The encoder failed, it wrote past its budget, or staging couldn't write it.
            _ => RecordingState::Failed(RecordingFailure::Lost),
        }
    }
}

/// What the client is shown while recording.
#[derive(Default)]
struct Shown {
    elapsed_ms: u64,
    levels: VecDeque<i8>,
}

impl Shown {
    fn read(&mut self, recorded_ms: u64, level_dbov: Option<i8>) {
        self.elapsed_ms = recorded_ms;
        if self.levels.len() == RECORDING_LEVELS {
            self.levels.pop_front();
        }
        self.levels.push_back(level_dbov.unwrap_or(-127));
    }

    fn recording(&self) -> RecordingState {
        RecordingState::Recording {
            elapsed_ms: self.elapsed_ms,
            levels: self.levels.iter().copied().collect(),
        }
    }
}

fn refused(refusal: RecorderRefusal) -> RecordingFailure {
    match refusal {
        RecorderRefusal::MicrophoneUnavailable => RecordingFailure::MicrophoneUnavailable,
        RecorderRefusal::MicrophoneBusy => RecordingFailure::MicrophoneBusy,
        RecorderRefusal::Unsupported => RecordingFailure::Unsupported,
    }
}

/// Drops a lease off the async workers, as closing a device can block, and waits for it: the
/// microphone is closed before the ending is published.
async fn release(lease: Box<dyn RecorderLease>) {
    let _ = tokio::task::spawn_blocking(move || drop(lease)).await;
}

async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}
