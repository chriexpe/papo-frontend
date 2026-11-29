//! A stream's download: one request at a time from where reading is, written into the partial
//! file at the offsets it carries, never more than `READ_AHEAD_BYTES` ahead of the reader. A
//! read waiting far from that request (a seek) reopens it there; bytes already written are
//! skipped, not asked for again. The first answer decides how: 206 means the server serves
//! ranges, 200 means it sends the whole file, which is then read once from its start and never
//! asked for again. Once every byte is in, the file is promoted under this account's reference.
//!
//! Owns the network side of one stream; the reader's side and opening are `stream`'s.

use super::{
    MediaStream, READ_AHEAD_BYTES, Shared, Wanted,
    staging::{self, Partial},
};
use crate::media::{MediaError, MediaSource, download::denied, flights::Flight, index::Reference};
use crate::{Session, generation::Epoch};
use papo_api::media::{BodyRoute, ByteRange, MediaBody};
use std::sync::Arc;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// The largest file a stream downloads: the attachment limit.
const MAX_STREAM_BYTES: u64 = crate::MAX_ATTACHMENT_BYTES;

/// Opens `source`'s download from its start, holding `flight`: the first answer tells the file's
/// length and whether the server serves ranges.
pub(super) async fn open(
    session: &Session,
    epoch: &Epoch,
    source: &MediaSource,
    flight: Flight,
) -> Result<MediaStream, MediaError> {
    let rest = crate::scoped_request::authenticated(session, epoch).await?;
    let first = match request(session, epoch, &rest, source, 0).await {
        Ok(first) => first,
        Err(error) => return Err(denial(session, epoch, source, Some(flight), error).await),
    };
    let (total_bytes, whole) = match first.status() {
        206 => {
            let (start, _, total) = first
                .content_range()
                .and_then(crate::media::ranges::parse_content_range)
                .ok_or(MediaError::InvalidData)?;
            if start != 0 {
                return Err(MediaError::InvalidData);
            }
            (Some(total.ok_or(MediaError::InvalidData)?), false)
        }
        _ => (first.length_bytes(), true),
    };
    if total_bytes.is_some_and(|total| total > MAX_STREAM_BYTES) {
        return Err(MediaError::TooLarge);
    }
    let store = &session.client.inner.media;
    let seed = [
        crate::media::index::account_key(session.account()),
        crate::media::index::source_key(source)?,
    ]
    .concat();
    let partial = Partial::create(&store.root, &seed)?;
    let (shared, stop) = super::shared(total_bytes, partial);
    let download = Download {
        session: session.clone(),
        epoch: epoch.clone(),
        source: source.clone(),
        rest,
        flight: Some(flight),
        shared: Arc::clone(&shared),
        whole,
        content_type: first.content_type().map(str::to_owned),
        length_bytes: total_bytes,
    };
    let token = session.inner.tasks.token();
    let cancel = stop.clone();
    tokio::spawn(async move {
        let _token = token;
        download.run(first, cancel).await;
    });
    Ok(MediaStream {
        shared,
        _stop: Some(stop.drop_guard()),
    })
}

/// The route `source`'s bytes are read from.
fn route(source: &MediaSource) -> Result<BodyRoute<'_>, MediaError> {
    match source {
        MediaSource::Attachment(id) => Ok(BodyRoute::Attachment(*id)),
        MediaSource::EmbedVideo(id) => Ok(BodyRoute::EmbedVideo(*id)),
        MediaSource::Blob(id) => Ok(BodyRoute::Blob(id)),
        _ => Err(MediaError::InvalidData),
    }
}

/// Asks for `source`'s bytes from `from` on. A denial is the caller's to act on, with its
/// flight (`service::deny`).
async fn request(
    session: &Session,
    epoch: &Epoch,
    rest: &papo_api::RestClient,
    source: &MediaSource,
    from: u64,
) -> Result<MediaBody, MediaError> {
    let range = Some(ByteRange::From { start_bytes: from });
    let asked = rest.media_body(route(source)?, range, MAX_STREAM_BYTES);
    let answered = tokio::select! {
        biased;
        () = epoch.cancel.cancelled() => return Err(crate::ClientError::Superseded.into()),
        answered = tokio::time::timeout(session.client.inner.config.request_timeout, asked) => {
            answered.map_err(|_| crate::ClientError::Timeout)?
        }
    };
    answered.map_err(MediaError::Transport)
}

/// A denial's error, after revoking what this account holds of `source` if `flight` is still
/// the registered one, as a download's denial does.
async fn denial(
    session: &Session,
    epoch: &Epoch,
    source: &MediaSource,
    flight: Option<Flight>,
    error: MediaError,
) -> MediaError {
    if denied(&error)
        && let Some(flight) = flight
    {
        crate::media::service::deny(session, epoch, source, flight, error.clone()).await;
    }
    error
}

/// How a download's requests ended.
enum Pumped {
    /// Every byte is in.
    Complete,
    /// A whole answer ended without every byte; it is not asked for again.
    Ended,
}

/// One stream's download.
struct Download {
    session: Session,
    epoch: Epoch,
    source: MediaSource,
    rest: papo_api::RestClient,
    /// The representation's registration, until the file is promoted.
    flight: Option<Flight>,
    shared: Arc<Shared>,
    /// The server sent the whole file for a range request: no other request is made.
    whole: bool,
    content_type: Option<String>,
    /// The file's length: the stated total, or, for a whole answer without one, where it ended.
    length_bytes: Option<u64>,
}

impl Download {
    async fn run(mut self, first: MediaBody, stop: CancellationToken) {
        // A stopping session waits for this task, so it never outlasts the session's root,
        // however long a paused reader leaves it waiting.
        let root = self.session.inner.root.clone();
        let pumped = tokio::select! {
            biased;
            () = root.cancelled() => Some(Err(MediaError::TaskStopped)),
            () = stop.cancelled() => None,
            pumped = self.pump(first) => Some(pumped),
        };
        let pumped = match pumped {
            Some(pumped) => pumped,
            // The reader left as the last bytes came in: they are stored all the same.
            None if self.complete() => Ok(Pumped::Complete),
            None => return,
        };
        // Once every byte is in, storing it is never cut short, even by the stream's end.
        let ended = match pumped {
            Ok(Pumped::Complete) => self.promote().await,
            Ok(Pumped::Ended) => Ok(()),
            Err(failure) => Err(failure),
        };
        let mut state = self.shared.lock();
        match ended {
            Ok(()) => state.ended = true,
            Err(failure) => state.failed = Some(failure),
        }
        drop(state);
        self.shared.written.send_modify(|count| *count += 1);
    }

    /// Downloads until every byte is in, or a whole answer ends.
    async fn pump(&mut self, first: MediaBody) -> Result<Pumped, MediaError> {
        let mut wanted = self.shared.wanted.subscribe();
        let mut body = first;
        let mut at = 0;
        loop {
            let reopen = self.fill(&mut body, &mut at, &mut wanted).await?;
            if self.whole && reopen.is_none() && self.length_bytes.is_none() {
                // A whole answer without a length ends where its bytes did.
                self.length_bytes = Some(at);
            }
            if self.complete() {
                return Ok(Pumped::Complete);
            }
            if self.whole {
                // Never asked for again: what it left out stays out.
                return Ok(Pumped::Ended);
            }
            let from = match reopen {
                Some(from) => from,
                None => self.next_wanted(&mut wanted).await?,
            };
            body = match request(&self.session, &self.epoch, &self.rest, &self.source, from).await {
                Ok(body) => body,
                Err(error) => {
                    let flight = self.flight.take();
                    let session = &self.session;
                    return Err(denial(session, &self.epoch, &self.source, flight, error).await);
                }
            };
            at = if body.status() == 206 {
                let (start, _, total) = body
                    .content_range()
                    .and_then(crate::media::ranges::parse_content_range)
                    .ok_or(MediaError::InvalidData)?;
                // Each range is of the same file: its start as asked, its total as first stated.
                let other_file = total
                    .zip(self.length_bytes)
                    .is_some_and(|(total, length)| total != length);
                if start != from || other_file {
                    return Err(MediaError::InvalidData);
                }
                from
            } else {
                // The server stopped serving ranges: this answer is the whole file.
                self.whole = true;
                0
            };
        }
    }

    /// Writes `body` from `at` on. Returns where to ask next when a read waits elsewhere or the
    /// bytes ahead are written already; none at the body's end.
    async fn fill(
        &self,
        body: &mut MediaBody,
        at: &mut u64,
        wanted: &mut watch::Receiver<Wanted>,
    ) -> Result<Option<u64>, MediaError> {
        loop {
            // Paced by the reader; a read waiting far away takes the request there.
            loop {
                let reader = *wanted.borrow_and_update();
                if !self.whole
                    && let Some(waiting) = reader.waiting_at
                    && self.far(waiting, *at)
                {
                    return Ok(Some(waiting));
                }
                if *at <= reader.reading_at().saturating_add(READ_AHEAD_BYTES) {
                    break;
                }
                if wanted.changed().await.is_err() {
                    return Err(MediaError::TaskStopped);
                }
            }
            let chunk = tokio::time::timeout(
                self.session.client.inner.config.request_timeout,
                body.next_chunk(),
            )
            .await
            .map_err(|_| crate::ClientError::Timeout)?
            .map_err(MediaError::Transport)?;
            let Some(chunk) = chunk else {
                return Ok(None);
            };
            let start = *at;
            let end = start.saturating_add(chunk.len() as u64);
            if self.length_bytes.is_some_and(|length| end > length) {
                return Err(MediaError::InvalidData);
            }
            let path = self.shared.lock().path.clone();
            tokio::task::spawn_blocking(move || staging::write_at(&path, start, &chunk))
                .await
                .map_err(|_| MediaError::TaskStopped)??;
            self.shared.lock().coverage.insert(start, end);
            self.shared.written.send_modify(|count| *count += 1);
            *at = end;
            if self.complete() {
                return Ok(None);
            }
            if !self.whole
                && let Some(written_to) = self.shared.lock().coverage.end_of(end)
            {
                // Joined bytes written before: ask again past them.
                return Ok(Some(written_to));
            }
        }
    }

    /// Whether a read waiting at `waiting` is beyond what a request at `at` soon writes.
    fn far(&self, waiting: u64, at: u64) -> bool {
        !self
            .shared
            .lock()
            .coverage
            .covers(waiting, waiting.saturating_add(1))
            && (waiting < at || waiting > at.saturating_add(READ_AHEAD_BYTES))
    }

    /// Where to ask next: the first byte not written from where the reader reads or waits,
    /// once that is within the read-ahead.
    async fn next_wanted(&self, wanted: &mut watch::Receiver<Wanted>) -> Result<u64, MediaError> {
        loop {
            let reader = *wanted.borrow_and_update();
            let target = reader.waiting_at.unwrap_or(reader.read_at);
            let from = self.shared.lock().coverage.end_of(target).unwrap_or(target);
            let inside = self.length_bytes.is_none_or(|length| from < length);
            if inside && from <= reader.reading_at().saturating_add(READ_AHEAD_BYTES) {
                return Ok(from);
            }
            if wanted.changed().await.is_err() {
                return Err(MediaError::TaskStopped);
            }
        }
    }

    fn complete(&self) -> bool {
        self.length_bytes
            .is_some_and(|length| self.shared.lock().coverage.complete(length))
    }

    /// Every byte is in: hashed, then moved to its content path under this account's
    /// reference, if the registration still stands. The reader reads on from the moved file, or
    /// from the partial one when the move fails.
    async fn promote(&mut self) -> Result<(), MediaError> {
        let Some(path) = self
            .shared
            .lock()
            .partial
            .as_ref()
            .map(|partial| partial.path().to_owned())
        else {
            return Ok(());
        };
        let digest = tokio::task::spawn_blocking(move || staging::hash_file(&path))
            .await
            .map_err(|_| MediaError::TaskStopped)??;
        let store = self.session.client.inner.media.clone();
        let _gate = Arc::clone(&store.gate).lock_owned().await;
        let Some(flight) = self.flight.take() else {
            return Ok(());
        };
        if !flight.is_current() {
            // Invalidated meanwhile: the bytes stay out of the store, and go with the stream.
            return Ok(());
        }
        self.session.inner.epochs.validate(self.epoch.generation)?;
        let (root, pins, shared) = (
            store.root.clone(),
            store.pins.clone(),
            Arc::clone(&self.shared),
        );
        let target = tokio::task::spawn_blocking(move || {
            // Under the reader's lock, so a read finds the file where its path says. No collector
            // runs meanwhile: this holds the media gate.
            let mut state = shared.lock();
            let partial = state.partial.as_mut().ok_or(MediaError::Unavailable)?;
            let target = staging::promote(&root, partial, digest, &pins)?;
            state.path.clone_from(&target);
            state.pin = Some(pins.pin(digest));
            Ok::<_, MediaError>(target)
        })
        .await
        .map_err(|_| MediaError::TaskStopped)??;
        store.verified.record(digest, &target);
        let reference = Reference {
            digest,
            content_type: self.content_type.clone(),
            range: None,
        };
        store
            .grant(
                self.session.clone(),
                self.epoch.generation,
                self.source.clone(),
                reference,
            )
            .await?;
        // Its waiters look again, and find the file held.
        drop(flight);
        Ok(())
    }
}
