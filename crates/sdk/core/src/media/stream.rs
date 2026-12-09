//! Reading a video's bytes by ranges as playback asks for them (`docs/papo-desktop.md` §5),
//! instead of holding the whole file in memory.
//!
//! A held file (this account's reference to a whole representation) is pinned, checked once
//! against its digest, and read in place. A file not held downloads as playback reads: one
//! request from where reading is, written into a private partial file at the offsets it
//! carries, running at most [`READ_AHEAD_BYTES`] ahead of the reader; a read past what that
//! request fills (a seek) starts one request there, and bytes already written are not asked for
//! again. Once every byte is in, the file is hashed and promoted into content-addressed storage
//! under this account's reference, as a whole download would be. A server that answers a range
//! request with the whole file (200) is read once, from its start, and never asked again.
//!
//! A download holds the representation's flight registration (`flights`), so an invalidation
//! during it keeps its bytes out of the store, and a whole fetch meanwhile waits on it. It takes
//! no fetch slot: its read-ahead paces it, and pictures keep both slots.
//!
//! Owns the reader's side and opening; the download loop is `pump`'s, the files `staging`'s,
//! which bytes are written `coverage`'s.

mod coverage;
mod pump;
mod reader;
mod staging;

use super::{
    MediaError, MediaService, MediaSource,
    flights::{self, Joined},
    pins::ReadPin,
};
use crate::{Generated, Session, generation::Epoch};
use coverage::Coverage;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use tokio::sync::watch;
use tokio_util::sync::{CancellationToken, DropGuard};

pub(in crate::media) use staging::Verified;

/// How far a download may run ahead of where the reader reads.
const READ_AHEAD_BYTES: u64 = 8 * 1024 * 1024;

/// A representation read by ranges. Dropping it stops its download; a file not complete by then
/// is removed.
pub struct MediaStream {
    shared: Arc<Shared>,
    _stop: Option<DropGuard>,
}

/// What the reader and the download share.
struct Shared {
    /// File reads outlive a stopped download or client without retaining either owner.
    reader: reader::FileReader,
    /// The file's length, when known: a whole answer without a length leaves it out.
    total_bytes: Option<u64>,
    state: Mutex<State>,
    /// Moves on every write the download makes, and when it ends.
    written: watch::Sender<u64>,
    /// Where the reader reads, and where it asked for bytes not written yet.
    wanted: watch::Sender<Wanted>,
}

/// The reader's position, for the download.
#[derive(Clone, Copy, Default)]
struct Wanted {
    /// The end of the last read.
    read_at: u64,
    /// A read waiting for bytes not written: the first one it lacks.
    waiting_at: Option<u64>,
}

impl Wanted {
    /// Where reading is: a waiting read's start, else the end of the last read. The download
    /// runs ahead of this.
    fn reading_at(self) -> u64 {
        self.waiting_at.unwrap_or(self.read_at)
    }
}

struct State {
    coverage: Coverage,
    /// The partial file, or the content file once held.
    path: PathBuf,
    /// The partial file being written, until promoted: it lives as long as its reader.
    partial: Option<staging::Partial>,
    /// Why the download stopped, when it failed.
    failed: Option<MediaError>,
    /// The download ended without every byte (a whole answer that broke off).
    ended: bool,
    /// Keeps a held file from eviction and collection while it is read.
    pin: Option<ReadPin>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl MediaStream {
    /// The file's length in bytes, when known.
    #[must_use]
    pub fn total_bytes(&self) -> Option<u64> {
        self.shared.total_bytes
    }

    /// The bytes `[offset, offset + length)`, cut at the file's end, once they are written; an
    /// empty answer past the end. Already-written bytes remain readable after the client shuts
    /// down, including from a foreign executor. Shutdown still stops downloads and missing bytes
    /// return their stopped-download failure.
    /// Retained local reads after runtime shutdown use short-lived file workers, bounded to two
    /// concurrent reads process-wide, and therefore pay thread-start cost.
    /// # Errors
    /// Returns the download's failure, unavailable when it ended before these bytes or the file
    /// cannot be read, and `TaskStopped` when a file worker cannot start or fails.
    pub async fn read(&self, offset: u64, length: usize) -> Result<Vec<u8>, MediaError> {
        let asked_end = offset.saturating_add(length as u64);
        let mut end = self
            .shared
            .total_bytes
            .map_or(asked_end, |total| asked_end.min(total));
        if offset >= end {
            return Ok(Vec::new());
        }
        let mut written = self.shared.written.subscribe();
        loop {
            written.borrow_and_update();
            let (path, missing_from) = {
                let state = self.shared.lock();
                // The first byte of this read not written yet: what the download is asked for.
                let missing_from = state.coverage.end_of(offset).unwrap_or(offset);
                let path = if state.coverage.covers(offset, end) {
                    Some(state.path.clone())
                } else if let Some(failure) = &state.failed {
                    return Err(failure.clone());
                } else if state.ended {
                    // A file of no stated length ends where its bytes did: a read past that
                    // end is empty, and one across it gets the bytes up to it.
                    let written_to = state.coverage.end_of(0).unwrap_or(0);
                    if self.shared.total_bytes.is_some() {
                        return Err(MediaError::Unavailable);
                    }
                    if offset >= written_to {
                        return Ok(Vec::new());
                    }
                    end = written_to;
                    Some(state.path.clone())
                } else {
                    None
                };
                (path, missing_from)
            };
            if let Some(path) = path {
                self.shared.wanted.send_modify(|wanted| {
                    wanted.read_at = end;
                    wanted.waiting_at = None;
                });
                return self
                    .shared
                    .reader
                    .read(&self.shared, path, offset, end)
                    .await;
            }
            self.shared
                .wanted
                .send_modify(|wanted| wanted.waiting_at = Some(missing_from));
            if written.changed().await.is_err() {
                return Err(MediaError::TaskStopped);
            }
        }
    }
}

impl MediaService {
    /// Opens whole encoded media (`Attachment`, `EmbedVideo`, `Blob` or retained `OwnedGif`) for reading by ranges: from
    /// this account's held file, else downloading as it is read. Disk first, like `fetch`.
    /// Admission happens when opening the stream. Bytes already available to that
    /// stream remain readable across later access changes. New opens and promotion
    /// into the account cache are separately fenced.
    /// # Errors
    /// Returns invalid data for another source, a file past the attachment limit as too large,
    /// and lifecycle, backend, filesystem or storage failures.
    pub async fn stream(&self, source: MediaSource) -> Result<Generated<MediaStream>, MediaError> {
        if !matches!(
            source,
            MediaSource::Attachment(_)
                | MediaSource::EmbedVideo(_)
                | MediaSource::Blob(_)
                | MediaSource::OwnedGif(_)
        ) {
            return Err(MediaError::InvalidData);
        }
        self.run(move |session, epoch| async move {
            let value = loop {
                if let Some(stream) = held(&session, &epoch, &source).await? {
                    break stream;
                }
                if matches!(source, MediaSource::OwnedGif(_)) {
                    return Err(MediaError::Unavailable);
                }
                match session.client.inner.media.flights.join(
                    session.account(),
                    epoch.generation,
                    &source,
                )? {
                    // A whole download runs: once it lands, the file is held.
                    Joined::Waiting(waiting) => {
                        flights::landed(waiting).await;
                    }
                    Joined::Started(flight, _) => {
                        break pump::open(&session, &epoch, &source, flight).await?;
                    }
                }
            };
            Ok(Generated {
                generation: epoch.generation,
                value,
            })
        })
        .await
    }
}

/// This account's held whole `source`, pinned and checked once against its digest; none when
/// not held, or when its file no longer matches (its reference is then dropped).
async fn held(
    session: &Session,
    epoch: &Epoch,
    source: &MediaSource,
) -> Result<Option<MediaStream>, MediaError> {
    let store = &session.client.inner.media;
    let (reference, pin) = {
        let _gate = store.gate.lock().await;
        session.inner.epochs.validate(epoch.generation)?;
        match store.reference(session.account(), source).await? {
            Some(reference) if reference.range.is_none() => {
                let pin = store.pins.pin(reference.digest);
                (reference, pin)
            }
            _ => return Ok(None),
        }
    };
    let path = store.content_path(&reference.digest);
    let (verified, digest, checked) = (store.verified.clone(), reference.digest, path.clone());
    let sound = tokio::task::spawn_blocking(move || {
        let length = std::fs::metadata(&checked).map(|metadata| metadata.len());
        verified
            .check(digest, &checked)
            .map(|sound| (sound, length.ok()))
    })
    .await
    .map_err(|_| MediaError::TaskStopped)?;
    let (true, Some(total)) = sound.unwrap_or((false, None)) else {
        let _gate = store.gate.lock().await;
        store
            .revoke_current(session, epoch.generation, source)
            .await?;
        return Ok(None);
    };
    let mut coverage = Coverage::default();
    coverage.insert(0, total);
    Ok(Some(MediaStream {
        shared: Arc::new(Shared {
            reader: reader::FileReader::new(),
            total_bytes: Some(total),
            state: Mutex::new(State {
                coverage,
                path,
                partial: None,
                failed: None,
                ended: true,
                pin: Some(pin),
            }),
            written: watch::channel(0).0,
            wanted: watch::channel(Wanted::default()).0,
        }),
        _stop: None,
    }))
}

/// A stream's state before its download starts, with a stop that the stream's drop fires.
fn shared(total_bytes: Option<u64>, partial: staging::Partial) -> (Arc<Shared>, CancellationToken) {
    let shared = Arc::new(Shared {
        reader: reader::FileReader::new(),
        total_bytes,
        state: Mutex::new(State {
            coverage: Coverage::default(),
            path: partial.path().to_owned(),
            partial: Some(partial),
            failed: None,
            ended: false,
            pin: None,
        }),
        written: watch::channel(0).0,
        wanted: watch::channel(Wanted::default()).0,
    });
    (shared, CancellationToken::new())
}

#[cfg(test)]
mod tests {
    //! How a read meets the end of a file of no stated length.
    use super::*;

    #[test]
    fn written_bytes_outlive_the_owner_runtime_without_an_ambient_tokio_executor() {
        use std::{
            future::Future,
            pin::pin,
            task::{Context, Poll, Wake, Waker},
        };
        struct ThreadWake(std::thread::Thread);
        impl Wake for ThreadWake {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let runtime = tokio::runtime::Runtime::new().expect("SDK executor");
        let directory = tempfile::tempdir().expect("directory");
        let root = crate::DataRoot::new(directory.path());
        let stream = {
            let _entered = runtime.enter();
            let partial = staging::Partial::create(&root, b"seed").expect("partial file");
            let (shared, _stop) = shared(Some(4), partial);
            let path = shared.lock().path.clone();
            staging::write_at(&path, 0, b"data").expect("written");
            shared.lock().coverage.insert(0, 4);
            MediaStream {
                shared,
                _stop: None,
            }
        };
        let read = || {
            assert!(tokio::runtime::Handle::try_current().is_err());
            let waker = Waker::from(Arc::new(ThreadWake(std::thread::current())));
            let mut context = Context::from_waker(&waker);
            let mut read = pin!(stream.read(0, 4));
            loop {
                match read.as_mut().poll(&mut context) {
                    Poll::Ready(bytes) => {
                        assert_eq!(bytes.expect("read"), b"data");
                        break;
                    }
                    Poll::Pending => std::thread::park(),
                }
            }
        };
        read();
        drop(runtime);
        read();
        let path = stream.shared.lock().path.clone();
        drop(stream);
        assert!(
            !path.exists(),
            "completed reads release the partial before delivery"
        );
    }

    #[tokio::test]
    async fn a_read_across_the_end_of_a_file_of_no_stated_length_gets_its_last_bytes() {
        let directory = tempfile::tempdir().expect("a directory");
        let root = crate::DataRoot::new(directory.path());
        let partial = staging::Partial::create(&root, b"seed").expect("a partial file");
        let (shared, _stop) = shared(None, partial);
        let path = shared.lock().path.clone();
        staging::write_at(&path, 0, b"0123456789").expect("written");
        {
            let mut state = shared.lock();
            state.coverage.insert(0, 10);
            state.ended = true;
        }
        let stream = MediaStream {
            shared,
            _stop: None,
        };
        assert_eq!(stream.read(6, 8).await.expect("the last bytes"), b"6789");
        assert_eq!(stream.read(10, 8).await.expect("past the end"), b"");
    }
}
