//! The encoded recording as staging reads it: a blocking [`Read`] over what the recorder's sink
//! delivers, run on staging's blocking worker (`file_io.rs`).
//!
//! It ends the copy one of three ways: end of file once the recorder finished a recording with
//! audio, so staging publishes the blob; an error otherwise, so staging removes its temporary
//! file; or an error as soon as the recording is abandoned (cancelled, or its account closed),
//! which it checks between deliveries, so a stalled recorder never holds up shutdown. The sink
//! counts what the recorder writes against the recording's budget and asks the lifecycle to stop
//! once only the margin for the recorder's last bytes is left; the stream refuses anything past
//! the whole budget. How it ended is left in [`Ending`] for the lifecycle.

use super::port::{RecorderEnd, RecorderFailure, RecordingSink};
use std::{
    io::{Error, Read},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    time::Duration,
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// Deliveries waiting for staging; a recorder writing faster than storage blocks after these.
const BUFFERED_DELIVERIES: usize = 256;

/// Progress readings waiting for the lifecycle.
const BUFFERED_READINGS: usize = 32;

/// How often a waiting read looks whether the recording was abandoned.
const ABANDON_CHECK: Duration = Duration::from_millis(50);

/// Room kept under the budget for what a recorder writes after it is asked to stop (Opus's last
/// packets and the final Ogg page are a few kilobytes).
pub(super) const FINISH_MARGIN_BYTES: u64 = 64 * 1024;

/// What a recorder's sink delivers.
pub(crate) enum Delivery {
    Bytes(Vec<u8>),
    Finished { recorded_ms: u64, end: RecorderEnd },
    Failed(RecorderFailure),
}

/// How the stream ended, once it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    /// Complete: staging published it.
    Finished { recorded_ms: u64, end: RecorderEnd },
    /// The recorder finished with no audio.
    Empty,
    /// The recorder failed, or dropped its sink without ending.
    Failed(RecorderFailure),
    /// The recorder wrote past the budget, margin included.
    OverBudget,
    /// Abandoned before it ended.
    Abandoned,
}

/// What the lifecycle keeps of a stream: how it ended, and its call to stop.
#[derive(Clone)]
pub(crate) struct StreamWatch {
    ending: Arc<Mutex<Option<Ending>>>,
    /// Notified once, when the budget less the margin is written.
    pub budget_spent: Arc<Notify>,
}

/// The sink's count of what its recorder wrote, against the budget less the margin.
pub(crate) struct WrittenBytes {
    written: AtomicU64,
    soft_limit: u64,
    spent: Arc<Notify>,
}

impl WrittenBytes {
    /// Counts `count` more bytes; the first time the soft limit is reached, asks to stop.
    pub fn add(&self, count: u64) {
        let before = self.written.fetch_add(count, Ordering::AcqRel);
        if before < self.soft_limit && before.saturating_add(count) >= self.soft_limit {
            self.spent.notify_one();
        }
    }
}

impl StreamWatch {
    pub fn ending(&self) -> Option<Ending> {
        *self.ending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The recording's bytes for staging.
pub(crate) struct EncodedStream {
    deliveries: Receiver<Delivery>,
    /// The delivery being read, and how far.
    current: Vec<u8>,
    offset: usize,
    abandoned: CancellationToken,
    read_bytes: u64,
    budget_bytes: u64,
    watch: StreamWatch,
}

/// A new stream holding at most `budget_bytes`, the sink its recorder writes to, the readings the
/// lifecycle shows, and what the lifecycle watches. `abandoned` stops it.
pub(crate) fn channel(
    budget_bytes: u64,
    abandoned: CancellationToken,
) -> (
    EncodedStream,
    RecordingSink,
    tokio::sync::mpsc::Receiver<super::port::Progress>,
    StreamWatch,
) {
    let (chunks, deliveries) = mpsc::sync_channel(BUFFERED_DELIVERIES);
    let (progress, readings) = tokio::sync::mpsc::channel(BUFFERED_READINGS);
    let watch = StreamWatch {
        ending: Arc::new(Mutex::new(None)),
        budget_spent: Arc::new(Notify::new()),
    };
    let written = Arc::new(WrittenBytes {
        written: AtomicU64::new(0),
        soft_limit: budget_bytes.saturating_sub(FINISH_MARGIN_BYTES),
        spent: Arc::clone(&watch.budget_spent),
    });
    let stream = EncodedStream {
        deliveries,
        current: Vec::new(),
        offset: 0,
        abandoned,
        read_bytes: 0,
        budget_bytes,
        watch: watch.clone(),
    };
    let sink = RecordingSink {
        chunks,
        progress,
        written,
    };
    (stream, sink, readings, watch)
}

impl EncodedStream {
    /// Records how it ended (the first ending stands) and, for anything but completion, the
    /// error that makes staging drop its copy.
    fn end(&self, ending: Ending) -> std::io::Result<usize> {
        let mut slot = self
            .watch
            .ending
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let ending = *slot.get_or_insert(ending);
        match ending {
            Ending::Finished { .. } => Ok(0),
            // Not `Interrupted`: staging's copy loop retries that one.
            _ => Err(Error::other("the recording was not kept")),
        }
    }

    /// Takes `bytes` as the next to read, within the budget.
    fn take(&mut self, bytes: Vec<u8>) -> std::io::Result<()> {
        self.read_bytes = self.read_bytes.saturating_add(bytes.len() as u64);
        if self.read_bytes > self.budget_bytes {
            self.end(Ending::OverBudget)?;
        }
        self.current = bytes;
        self.offset = 0;
        Ok(())
    }
}

impl Read for EncodedStream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.abandoned.is_cancelled() {
                return self.end(Ending::Abandoned);
            }
            let unread = &self.current[self.offset..];
            if !unread.is_empty() {
                let count = unread.len().min(buffer.len());
                buffer[..count].copy_from_slice(&unread[..count]);
                self.offset += count;
                return Ok(count);
            }
            match self.deliveries.recv_timeout(ABANDON_CHECK) {
                Ok(Delivery::Bytes(bytes)) => self.take(bytes)?,
                Ok(Delivery::Finished { recorded_ms: 0, .. }) => return self.end(Ending::Empty),
                Ok(Delivery::Finished { recorded_ms, end }) => {
                    return self.end(Ending::Finished { recorded_ms, end });
                }
                Ok(Delivery::Failed(failure)) => return self.end(Ending::Failed(failure)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return self.end(Ending::Failed(RecorderFailure::EncoderFailed));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(stream: &mut EncodedStream) -> std::io::Result<Vec<u8>> {
        let mut all = Vec::new();
        stream.read_to_end(&mut all)?;
        Ok(all)
    }

    #[test]
    fn a_finished_recording_reads_whole_then_ends() {
        let (mut stream, sink, _readings, watch) = channel(1 << 20, CancellationToken::new());
        sink.write(b"Ogg".to_vec()).unwrap();
        sink.write(b"S page".to_vec()).unwrap();
        sink.finish(1_500, RecorderEnd::Stopped);
        assert_eq!(read_all(&mut stream).unwrap(), b"OggS page");
        assert_eq!(
            watch.ending(),
            Some(Ending::Finished {
                recorded_ms: 1_500,
                end: RecorderEnd::Stopped
            })
        );
    }

    #[test]
    fn a_recording_without_audio_is_not_kept() {
        let (mut stream, sink, _readings, watch) = channel(1 << 20, CancellationToken::new());
        sink.write(b"OggS".to_vec()).unwrap();
        sink.finish(0, RecorderEnd::Stopped);
        assert!(read_all(&mut stream).is_err());
        assert_eq!(watch.ending(), Some(Ending::Empty));
    }

    #[test]
    fn a_failure_or_a_dropped_sink_is_not_kept() {
        let (mut stream, sink, _readings, watch) = channel(1 << 20, CancellationToken::new());
        sink.fail(RecorderFailure::DeviceFailed);
        assert!(read_all(&mut stream).is_err());
        assert_eq!(
            watch.ending(),
            Some(Ending::Failed(RecorderFailure::DeviceFailed))
        );

        let (mut stream, sink, _readings, watch) = channel(1 << 20, CancellationToken::new());
        drop(sink);
        assert!(read_all(&mut stream).is_err());
        assert_eq!(
            watch.ending(),
            Some(Ending::Failed(RecorderFailure::EncoderFailed))
        );
    }

    #[test]
    fn an_abandoned_recording_reads_as_not_kept_and_refuses_the_recorder() {
        let abandoned = CancellationToken::new();
        let (mut stream, sink, _readings, watch) = channel(1 << 20, abandoned.clone());
        sink.write(b"OggS".to_vec()).unwrap();
        abandoned.cancel();
        assert!(read_all(&mut stream).is_err());
        assert_eq!(watch.ending(), Some(Ending::Abandoned));
        drop(stream);
        assert_eq!(
            sink.write(b"late".to_vec()),
            Err(super::super::RecordingAbandoned)
        );
    }

    #[test]
    fn the_writer_is_asked_to_stop_at_the_margin_and_refused_past_the_budget() {
        let budget = FINISH_MARGIN_BYTES * 2;
        let (mut stream, sink, _readings, watch) = channel(budget, CancellationToken::new());
        let spent = watch.budget_spent.clone();
        let margin = usize::try_from(FINISH_MARGIN_BYTES).unwrap();
        sink.write(vec![1; margin - 1]).unwrap();
        assert!(
            futures_now(spent.notified()).is_none(),
            "not yet at the margin"
        );
        // Asked as it is written, before staging reads it.
        sink.write(vec![1; 1]).unwrap();
        assert!(futures_now(spent.notified()).is_some(), "asked to stop");
        // The margin takes the recorder's last bytes; past it the copy fails.
        sink.write(vec![1; margin + 1]).unwrap();
        let mut buffer = vec![0; margin * 4];
        while stream.read(&mut buffer).is_ok() {}
        assert_eq!(watch.ending(), Some(Ending::OverBudget));
    }

    /// Polls `future` once, without a runtime.
    fn futures_now<F: std::future::Future>(future: F) -> Option<F::Output> {
        let mut future = std::pin::pin!(future);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(output) => Some(output),
            std::task::Poll::Pending => None,
        }
    }
}
