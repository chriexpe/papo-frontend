//! Test doubles for both sides of the recorder port. [`FakeVoiceRecorder`] is a scriptable
//! recorder for SDK and client tests: no device, no clock; a test decides what each recording
//! writes, reports and how it ends, and sees whether it was asked to stop or was dropped.
//! [`recording_sink`] is the SDK's side for a real recorder's own tests: the sink staging would
//! read, without a client.

use super::port::{
    RecorderEnd, RecorderFailure, RecorderLease, RecorderRefusal, RecorderSettings, RecordingSink,
    VoiceRecorder,
};
use super::stream::{self, EncodedStream, Ending, StreamWatch};
use std::{
    io::Read,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio_util::sync::CancellationToken;

/// The fake recorder. Cheap to clone; clones share their recordings.
#[derive(Clone, Default)]
pub struct FakeVoiceRecorder {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    refuse_next: Option<RecorderRefusal>,
    /// The next start waits for this gate to open, as a device slow to open does.
    gate: Option<StartGate>,
    started: Vec<Arc<FakeRecording>>,
}

/// Holds a fake start until opened.
#[derive(Clone, Default)]
pub struct StartGate(Arc<(Mutex<bool>, std::sync::Condvar)>);

impl StartGate {
    /// Lets the held start go on.
    pub fn open(&self) {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.0.1.notify_all();
    }

    fn wait(&self) {
        let mut open = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        while !*open {
            open = self.0.1.wait(open).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// One recording the fake started, as a test drives it.
pub struct FakeRecording {
    /// What it was started with.
    pub settings: RecorderSettings,
    sink: Mutex<Option<RecordingSink>>,
    stop_asked: AtomicBool,
    /// The lease's release waits for this gate, as a device slow to close does.
    release_gate: Mutex<Option<StartGate>>,
    releasing: AtomicBool,
    dropped: Arc<AtomicBool>,
}

impl FakeVoiceRecorder {
    /// The next start is refused with `refusal`.
    pub fn refuse_next(&self, refusal: RecorderRefusal) {
        self.lock().refuse_next = Some(refusal);
    }

    /// The next start waits until the returned gate opens.
    #[must_use]
    pub fn hold_next_start(&self) -> StartGate {
        let gate = StartGate::default();
        self.lock().gate = Some(gate.clone());
        gate
    }

    /// Every recording started so far, oldest first.
    #[must_use]
    pub fn started(&self) -> Vec<Arc<FakeRecording>> {
        self.lock().started.clone()
    }

    /// The newest recording started.
    #[must_use]
    pub fn latest(&self) -> Option<Arc<FakeRecording>> {
        self.lock().started.last().cloned()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl VoiceRecorder for FakeVoiceRecorder {
    fn record(
        &self,
        settings: RecorderSettings,
        sink: RecordingSink,
    ) -> Result<Box<dyn RecorderLease>, RecorderRefusal> {
        let gate = self.lock().gate.take();
        if let Some(gate) = gate {
            gate.wait();
        }
        let mut inner = self.lock();
        if let Some(refusal) = inner.refuse_next.take() {
            return Err(refusal);
        }
        let recording = Arc::new(FakeRecording {
            settings,
            sink: Mutex::new(Some(sink)),
            stop_asked: AtomicBool::new(false),
            release_gate: Mutex::new(None),
            releasing: AtomicBool::new(false),
            dropped: Arc::new(AtomicBool::new(false)),
        });
        inner.started.push(Arc::clone(&recording));
        Ok(Box::new(FakeLease(recording)))
    }
}

impl FakeRecording {
    /// Writes encoded bytes; `false` once the SDK abandoned the recording or it ended.
    pub fn write(&self, bytes: &[u8]) -> bool {
        self.sink()
            .as_ref()
            .is_some_and(|sink| sink.write(bytes.to_vec()).is_ok())
    }

    /// Reports how much is recorded and the level.
    pub fn progress(&self, recorded_ms: u64, level_dbov: Option<i8>) {
        if let Some(sink) = self.sink().as_ref() {
            sink.progress(recorded_ms, level_dbov);
        }
    }

    /// Ends it cleanly, `recorded_ms` long.
    pub fn finish(&self, recorded_ms: u64, end: RecorderEnd) {
        if let Some(sink) = self.sink().take() {
            sink.finish(recorded_ms, end);
        }
    }

    /// Ends it with `failure`.
    pub fn fail(&self, failure: RecorderFailure) {
        if let Some(sink) = self.sink().take() {
            sink.fail(failure);
        }
    }

    /// Whether the SDK asked it to stop.
    #[must_use]
    pub fn stop_asked(&self) -> bool {
        self.stop_asked.load(Ordering::Acquire)
    }

    /// The release of this recording's lease waits until the returned gate opens.
    #[must_use]
    pub fn hold_release(&self) -> StartGate {
        let gate = StartGate::default();
        *self
            .release_gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(gate.clone());
        gate
    }

    /// Whether the SDK started releasing its lease.
    #[must_use]
    pub fn releasing(&self) -> bool {
        self.releasing.load(Ordering::Acquire)
    }

    /// Whether the SDK dropped its lease (the microphone would be closed).
    #[must_use]
    pub fn dropped(&self) -> bool {
        self.dropped.load(Ordering::Acquire)
    }

    fn sink(&self) -> MutexGuard<'_, Option<RecordingSink>> {
        self.sink.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct FakeLease(Arc<FakeRecording>);

impl RecorderLease for FakeLease {
    fn stop(&self) {
        self.0.stop_asked.store(true, Ordering::Release);
    }
}

impl Drop for FakeLease {
    fn drop(&mut self) {
        self.0.releasing.store(true, Ordering::Release);
        let gate = self
            .0
            .release_gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(gate) = gate {
            gate.wait();
        }
        self.0.dropped.store(true, Ordering::Release);
    }
}

/// How a recorder's output ended, as staging would have taken it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinkEnding {
    /// Complete, with this much audio: staging would keep it.
    Finished {
        /// Its length, as the recorder gave it.
        recorded_ms: u64,
        /// Why it ended.
        end: RecorderEnd,
    },
    /// Finished with no audio.
    Empty,
    /// The recorder failed, or dropped its sink without ending.
    Failed(RecorderFailure),
    /// Written past the budget.
    OverBudget,
    /// Abandoned by [`SinkProbe::abandon`].
    Abandoned,
}

/// The SDK's side of a sink, for a recorder's tests: reads what staging would.
pub struct SinkProbe {
    stream: Option<EncodedStream>,
    watch: StreamWatch,
    readings: tokio::sync::mpsc::Receiver<super::port::Progress>,
    abandoned: CancellationToken,
}

/// A sink holding at most `budget_bytes`, and its probe.
#[must_use]
pub fn recording_sink(budget_bytes: u64) -> (RecordingSink, SinkProbe) {
    let abandoned = CancellationToken::new();
    let (stream, sink, readings, watch) = stream::channel(budget_bytes, abandoned.clone());
    let probe = SinkProbe {
        stream: Some(stream),
        watch,
        readings,
        abandoned,
    };
    (sink, probe)
}

impl SinkProbe {
    /// Reads until the recording ends, as staging does: what was written, and how it ended.
    pub fn read_to_end(&mut self) -> (Vec<u8>, Option<SinkEnding>) {
        let mut bytes = Vec::new();
        if let Some(stream) = self.stream.as_mut() {
            let _ = stream.read_to_end(&mut bytes);
        }
        (bytes, self.ending())
    }

    /// How it ended, once it has.
    #[must_use]
    pub fn ending(&self) -> Option<SinkEnding> {
        self.watch.ending().map(|ending| match ending {
            Ending::Finished { recorded_ms, end } => SinkEnding::Finished { recorded_ms, end },
            Ending::Empty => SinkEnding::Empty,
            Ending::Failed(failure) => SinkEnding::Failed(failure),
            Ending::OverBudget => SinkEnding::OverBudget,
            Ending::Abandoned => SinkEnding::Abandoned,
        })
    }

    /// The progress readings so far, oldest first: the recorded length and the level.
    pub fn readings(&mut self) -> Vec<(u64, Option<i8>)> {
        let mut readings = Vec::new();
        while let Ok(reading) = self.readings.try_recv() {
            readings.push((reading.recorded_ms, reading.level_dbov));
        }
        readings
    }

    /// Abandons the recording, as a cancel does: the recorder's next write fails.
    pub fn abandon(&mut self) {
        self.abandoned.cancel();
        // As staging's next read would, which records the ending.
        if let Some(mut stream) = self.stream.take() {
            let _ = stream.read(&mut [0; 1]);
        }
    }
}
