//! The SDK's voice recorder (`papo_sdk::VoiceRecorder`) on GStreamer: one recording at a time,
//! on a thread of its own that reads the recording's graph (`recording_graph.rs`) and hands
//! its bytes, its length and its level to the SDK's sink.
//!
//! Who has the microphone. A call's microphone comes first: a recording doesn't start while a
//! call's microphone is open, and ends, kept, as soon as one opens. It counts as a capture of
//! the microphone outside calls, as Test microphone's does, so a call about to open its
//! microphone waits for it to let go (some devices can't be open twice). A recording doesn't
//! start while a microphone test holds the device either: the first owner keeps it. The SDK
//! keeps recordings out of calls before any of this; these rules hold the device itself.

use crate::{
    GstreamerMediaFactory, init_gstreamer,
    recording_graph::{Pulled, RecordingGraph, recording_available},
    test_session::CallLines,
};
use papo_sdk::{
    RecorderEnd, RecorderLease, RecorderRefusal, RecorderSettings, RecordingSink, VoiceRecorder,
};
use std::{
    sync::mpsc::{self, TryRecvError},
    time::{Duration, Instant},
};

/// How long a read of the graph waits for bytes, and so how soon a stop or a call is noticed.
const PULL_WAIT: Duration = Duration::from_millis(20);

/// How often the live display hears the length and the level.
const REPORT_PERIOD: Duration = Duration::from_millis(100);

impl VoiceRecorder for GstreamerMediaFactory {
    fn record(
        &self,
        settings: RecorderSettings,
        sink: RecordingSink,
    ) -> Result<Box<dyn RecorderLease>, RecorderRefusal> {
        if init_gstreamer().is_err() || !recording_available() {
            return Err(RecorderRefusal::Unsupported);
        }
        let held = self
            .call_lines
            .claim_microphone()
            .ok_or(RecorderRefusal::MicrophoneBusy)?;
        let graph = RecordingGraph::open(self.devices.as_ref(), settings, held)
            .ok_or(RecorderRefusal::MicrophoneUnavailable)?;
        // A call that opened its microphone while this one opened (the call waits for it only
        // so long) keeps it: this one closes again.
        if self.call_lines.open_line().is_some() {
            return Err(RecorderRefusal::MicrophoneBusy);
        }
        let (commands, inbox) = mpsc::channel();
        let calls = self.call_lines.clone();
        let thread = std::thread::Builder::new()
            .name("papo-recorder".into())
            .spawn(move || run(graph, sink, &inbox, &calls))
            // The graph went with the closure: the microphone is closed.
            .map_err(|_| RecorderRefusal::MicrophoneUnavailable)?;
        Ok(Box::new(Lease {
            commands: Some(commands),
            thread: Some(thread),
        }))
    }
}

enum Command {
    Stop,
}

/// The SDK's hold on a recording. Dropping it abandons the recording and waits for the thread
/// to close the graph (one read at most, or a write the SDK stopped taking), so the microphone
/// is closed when it returns; the SDK drops it off its async workers.
struct Lease {
    commands: Option<mpsc::Sender<Command>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl RecorderLease for Lease {
    fn stop(&self) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(Command::Stop);
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        // The thread hears the channel close at its next read.
        self.commands = None;
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::warn!("the recorder's thread panicked");
        }
    }
}

/// Reads `graph` into `sink` until it ends: finished (kept), failed, or abandoned (the lease
/// dropped, or the SDK no longer reading). Dropping the graph on return closes everything.
fn run(
    mut graph: RecordingGraph,
    sink: RecordingSink,
    commands: &mpsc::Receiver<Command>,
    calls: &CallLines,
) {
    let mut finishing: Option<RecorderEnd> = None;
    let mut next_report = Instant::now();
    loop {
        match commands.try_recv() {
            Ok(Command::Stop) if finishing.is_none() => {
                graph.finish();
                finishing = Some(RecorderEnd::Stopped);
            }
            Ok(Command::Stop) | Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return,
        }
        if finishing.is_none() && calls.open_line().is_some() {
            graph.finish();
            finishing = Some(RecorderEnd::MicrophoneTaken);
        }
        if let Some(failure) = graph.failure() {
            sink.fail(failure);
            return;
        }
        match graph.pull(PULL_WAIT) {
            Pulled::Bytes(bytes) => {
                if sink.write(bytes).is_err() {
                    return;
                }
            }
            Pulled::Nothing => {}
            Pulled::Ended => {
                // A source that ended by itself ends the recording as a stop would.
                let end = finishing.unwrap_or(RecorderEnd::Stopped);
                sink.finish(graph.recorded_ms(), end);
                return;
            }
        }
        if finishing.is_none() && Instant::now() >= next_report {
            next_report += REPORT_PERIOD;
            sink.progress(graph.recorded_ms(), graph.level_dbov());
        }
    }
}
