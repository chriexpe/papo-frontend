//! Bounded asynchronous attachment I/O; only short reference snapshots enter the SQLite writer.

use super::{
    ClientError, OutgoingError, StagedAttachment, Uuid,
    files::{self, AttachmentInput, Reference},
    persistence::{data_root, visible},
    stream::OpenedAttachment,
};
use crate::{Registry, Session};
use std::io::{Cursor, Read};

impl Registry {
    pub(super) async fn outgoing_collect(&self, session: Session) -> Result<(), OutgoingError> {
        let root = data_root(self)?;
        let guard = self
            .file_guard(&session, session.client.inner.outgoing_collection.clone())
            .await?;
        let account = session.account();
        let mut names = self
            .writer
            .write({
                let session = session.clone();
                move |tx| {
                    visible(tx, &session)?;
                    Ok::<_, OutgoingError>(files::referenced_names(account, tx)?)
                }
            })
            .await?;
        names.extend(session.inner.outgoing.pinned_names());
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let lease = self.lease.clone();
        tokio::task::spawn_blocking(move || {
            let (_guard, _token, _lease) = (guard, token, lease);
            if session.is_closed() {
                return Err(OutgoingError::Session(ClientError::Closed));
            }
            files::collect(&root, account, &names)?;
            // What a crashed run's exports left goes too; this run's jobs are never swept.
            super::export::sweep_scratch(&root, account).map_err(OutgoingError::from)
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)??;
        Ok(())
    }

    /// A slot for a copy or a read of staged files: a permit from `pool` (none for work that only
    /// checks metadata), and this account's shared `files_active` hold so shutdown waits for it.
    /// Never `files_serial`, which a copy takes only for an instant to publish its blob.
    pub(super) async fn copy_guard(
        &self,
        session: &Session,
        pool: Option<std::sync::Arc<tokio::sync::Semaphore>>,
    ) -> Result<
        (
            Option<tokio::sync::OwnedSemaphorePermit>,
            tokio::sync::OwnedRwLockReadGuard<()>,
        ),
        OutgoingError,
    > {
        let permit = match pool {
            Some(pool) => Some(tokio::select! {
                biased;
                () = session.inner.root.cancelled() => return Err(ClientError::Closed.into()),
                permit = pool.acquire_owned() => permit.map_err(|_| OutgoingError::InvalidState)?,
            }),
            None => None,
        };
        let active = tokio::select! {
            biased;
            () = session.inner.root.cancelled() => return Err(ClientError::Closed.into()),
            active = session.inner.outgoing.files_active.clone().read_owned() => active,
        };
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        Ok((permit, active))
    }

    /// Exclusive slot for collection: the collection permit and `files_serial`.
    pub(super) async fn file_guard(
        &self,
        session: &Session,
        pool: std::sync::Arc<tokio::sync::Semaphore>,
    ) -> Result<
        (
            tokio::sync::OwnedSemaphorePermit,
            tokio::sync::OwnedMutexGuard<()>,
        ),
        OutgoingError,
    > {
        // Acquire the profile-wide permit before locking this account's files_serial so an
        // unrelated account's bulk copies cannot stall SessionInner::stop() during removal.
        let permit = tokio::select! {
            biased;
            () = session.inner.root.cancelled() => return Err(ClientError::Closed.into()),
            permit = pool.acquire_owned() => permit.map_err(|_| OutgoingError::InvalidState)?,
        };
        let guard = tokio::select! {
            biased;
            () = session.inner.root.cancelled() => return Err(ClientError::Closed.into()),
            guard = session.inner.outgoing.files_serial.clone().lock_owned() => guard,
        };
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        Ok((permit, guard))
    }

    /// Streams one caller-supplied reader into this account's durable content-addressed staging
    /// on a bounded blocking task outside the SQLite writer.
    pub(super) async fn stage_reader<R: Read + Send + 'static>(
        &self,
        session: &Session,
        reader: R,
        identity: Uuid,
    ) -> Result<StagedAttachment, OutgoingError> {
        let pool = session.client.inner.outgoing_staging.clone();
        self.stage_reader_in(session, reader, identity, Some(pool), false)
            .await
    }

    /// [`Self::stage_reader`] for a caller's source, which may be an oversized video kept for
    /// trimming or fitting before Send (`files::source`).
    pub(super) async fn stage_source<R: Read + Send + 'static>(
        &self,
        session: &Session,
        reader: R,
        identity: Uuid,
    ) -> Result<StagedAttachment, OutgoingError> {
        let pool = session.client.inner.outgoing_staging.clone();
        self.stage_reader_in(session, reader, identity, Some(pool), true)
            .await
    }

    /// [`Self::stage_reader`] for a voice recording as it is made: it takes no copy slot, since
    /// it lasts as long as the person speaks and must never wait behind other copies (the client
    /// records one at a time). Its reader returns as soon as the session closes.
    pub(super) async fn stage_recording<R: Read + Send + 'static>(
        &self,
        session: &Session,
        reader: R,
    ) -> Result<StagedAttachment, OutgoingError> {
        self.stage_reader_in(session, reader, Uuid::nil(), None, false)
            .await
    }

    async fn stage_reader_in<R: Read + Send + 'static>(
        &self,
        session: &Session,
        reader: R,
        identity: Uuid,
        pool: Option<std::sync::Arc<tokio::sync::Semaphore>>,
        oversized_video: bool,
    ) -> Result<StagedAttachment, OutgoingError> {
        let guard = self.copy_guard(session, pool).await?;
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let root = data_root(self)?;
        let session = session.clone();
        let lease = self.lease.clone();
        let account = session.account();
        tokio::task::spawn_blocking(move || {
            let (_guard, _token, _lease) = (guard, token, lease);
            let mut notified = false;
            let gate = oversized_video.then(|| {
                files::SourceGate::new(
                    &root,
                    session.client.inner.outgoing_source_reserved.clone(),
                    session.client.inner.config.disk.staging_bytes,
                )
            });
            let (reference, (_serial, pin)) = files::stage_reader_published(
                &root,
                account,
                gate,
                reader,
                || session.is_closed(),
                || {
                    if !notified {
                        notified = true;
                        notify_staging_probe(&session, identity);
                    }
                },
                |name| publish_pinned(&session, name),
            )?;
            Ok(StagedAttachment::with_pin(
                account,
                reference.digest,
                reference.size_bytes,
                pin,
            ))
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)?
    }

    /// Stages inline caller bytes through the shared streaming writer and verifies already-staged
    /// references in exact attachment order.
    pub(super) async fn prepare_attachments(
        &self,
        session: &Session,
        inputs: Vec<AttachmentInput>,
        identity: Uuid,
    ) -> Result<(Vec<Reference>, i64), OutgoingError> {
        if inputs.is_empty() {
            return Ok((Vec::new(), 0));
        }
        // Checking already-staged files is metadata only and takes no copy slot, so an enqueue
        // under the queue's serial lock never waits for one unless it copies bytes itself.
        let copies = inputs
            .iter()
            .any(|input| matches!(input, AttachmentInput::Inline(_)));
        let pool = copies.then(|| session.client.inner.outgoing_files.clone());
        let guard = self.copy_guard(session, pool).await?;
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let root = data_root(self)?;
        let session = session.clone();
        let lease = self.lease.clone();
        let account = session.account();
        tokio::task::spawn_blocking(move || {
            let (_guard, _token, _lease) = (guard, token, lease);
            if session.is_closed() {
                return Err(ClientError::Closed.into());
            }
            let mut notified = false;
            let mut refs = Vec::with_capacity(inputs.len());
            for input in inputs {
                match input {
                    AttachmentInput::Inline(bytes) => {
                        // Callers hold the queue's serial lock until their commit, which keeps
                        // collection out; the pin covers the instant before that.
                        let (reference, published) = files::stage_reader_published(
                            &root,
                            account,
                            None,
                            Cursor::new(bytes),
                            || session.is_closed(),
                            || {
                                if !notified {
                                    notified = true;
                                    notify_staging_probe(&session, identity);
                                }
                            },
                            |name| publish_pinned(&session, name),
                        )?;
                        drop(published);
                        refs.push(reference);
                    }
                    AttachmentInput::Staged(reference) => {
                        files::verify_staged_metadata(&root, account, reference)?;
                        refs.push(reference);
                    }
                }
            }
            let total_bytes = files::total_reference_bytes(&refs)?;
            Ok((refs, total_bytes))
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)?
    }

    /// Opens a staged blob read-only for a client to draw it; no staging slot is taken, so a
    /// tile's picture never waits behind a large copy.
    pub(super) async fn open_staged_file(
        &self,
        session: &Session,
        staged: &StagedAttachment,
    ) -> Result<std::fs::File, OutgoingError> {
        if staged.account() != session.account() {
            return Err(OutgoingError::NotFound);
        }
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let root = data_root(self)?;
        let account = session.account();
        let reference = Reference {
            digest: *staged.digest(),
            size_bytes: staged.size_bytes(),
        };
        let lease = self.lease.clone();
        tokio::task::spawn_blocking(move || {
            let (_token, _lease) = (token, lease);
            files::open_source(&root, account, reference).map_err(|error| match error {
                crate::StorageError::Io(io) if io.kind() == std::io::ErrorKind::NotFound => {
                    OutgoingError::NotFound
                }
                other => other.into(),
            })
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)?
    }

    /// Streams SHA-256 verification of staged files outside any SQLite read transaction,
    /// tracked on `session.inner.tasks` so account removal drains open file handles first.
    pub(super) async fn verify_staged_files(
        &self,
        session: &Session,
        refs: Vec<Reference>,
    ) -> Result<(), OutgoingError> {
        if refs.is_empty() {
            return Ok(());
        }
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let root = data_root(self)?;
        let session = session.clone();
        let account = session.account();
        let lease = self.lease.clone();
        tokio::task::spawn_blocking(move || {
            let (_token, _lease) = (token, lease);
            files::verify(&root, account, &refs, || session.is_closed())
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)?
    }

    /// Opens validated staged files owned by `session` before committing `Sending`,
    /// tracked on `session.inner.tasks` so account removal cannot race open handles.
    pub(super) async fn open_upload_files(
        &self,
        session: &Session,
        items: Vec<(String, Reference)>,
    ) -> Result<Vec<OpenedAttachment>, OutgoingError> {
        if items.is_empty() {
            return Ok(Vec::new());
        }
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let root = data_root(self)?;
        let session = session.clone();
        let account = session.account();
        let lease = self.lease.clone();
        tokio::task::spawn_blocking(move || {
            let (_token, _lease) = (token, lease);
            if session.is_closed() {
                return Err(OutgoingError::Session(ClientError::Closed));
            }
            let mut opened = Vec::with_capacity(items.len());
            for (filename, reference) in items {
                let file = files::open_for_upload(&root, account, reference)?;
                opened.push(OpenedAttachment {
                    filename,
                    reference,
                    file,
                });
            }
            Ok(opened)
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)?
    }
}

/// Pins a finished blob under `files_serial`, so collection cannot run between the pin and the
/// blob appearing under its name. Runs on a blocking worker.
pub(super) fn publish_pinned(
    session: &Session,
    name: &str,
) -> (
    tokio::sync::OwnedMutexGuard<()>,
    std::sync::Arc<super::StagedPin>,
) {
    // Held until the blob is in place: the duplicate check, removal and rename of two copies of
    // the same content never interleave, and collection never sees the name unpinned.
    let serial = session
        .inner
        .outgoing
        .files_serial
        .clone()
        .blocking_lock_owned();
    let pin = session.inner.outgoing.pin_staged(name.to_owned());
    (serial, pin)
}

#[cfg(feature = "test-support")]
fn notify_staging_probe(session: &Session, identity: Uuid) {
    if let Some(probe) = &session.client.inner.config.outgoing_probe {
        session
            .client
            .inner
            .runtime
            .block_on(probe.reached(identity, super::OutgoingDispatchPhase::Staging));
    }
}

#[cfg(not(feature = "test-support"))]
fn notify_staging_probe(_session: &Session, _identity: Uuid) {}
