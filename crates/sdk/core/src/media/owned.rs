//! Owned expression refs share this store's exclusion and read pins; expressions owns durable intent.

use super::{MediaError, MediaSource, MediaStore};
use crate::{
    Generation, OutgoingAttachment, OutgoingError, Session, Uuid, expressions::owned::Origin,
};
use std::{
    fs::File,
    io::{self, Read},
    sync::Arc,
};

/// A finite local file reader retains its exact immutable source through ordinary outgoing copying.
pub(crate) struct OwnedReader {
    file: File,
    _pin: Arc<super::OwnedMediaPin>,
    _permit: tokio::sync::OwnedSemaphorePermit,
    _lease: Arc<crate::data_root::ProfileLease>,
}

impl Read for OwnedReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.file.read(buffer)
    }
}

impl MediaStore {
    pub(super) async fn retire_owned_account(
        &self,
        account: crate::AccountId,
    ) -> Result<(), MediaError> {
        let gate = Arc::new(Arc::clone(&self.gate).lock_owned().await);
        crate::expressions::owned::remove_account_refs(&self.registry, account).await?;
        loop {
            let digests =
                crate::expressions::owned::remove_account_batch(&self.registry, account).await?;
            if digests.is_empty() {
                return Ok(());
            }
            let protected = self.protected(digests.clone()).await?;
            for digest in digests {
                if protected.contains(&digest) || self.pins.contains(&digest) {
                    continue;
                }
                let cached = self
                    .writer
                    .cache_write(move |tx| -> Result<bool, MediaError> {
                        let cached: bool = tx.query_row(
                            "SELECT EXISTS(SELECT 1 FROM refs WHERE digest=?1)",
                            [digest.as_slice()],
                            |row| row.get(0),
                        )?;
                        if !cached {
                            tx.execute("DELETE FROM files WHERE digest=?1", [digest.as_slice()])?;
                        }
                        Ok(cached)
                    })
                    .await?;
                if cached {
                    continue;
                }
                let path = self.root.media_content(&digest);
                let verified = self.verified.clone();
                let held = Arc::clone(&gate);
                let lease = Arc::clone(&self.lease);
                tokio::task::spawn_blocking(move || {
                    let (_gate, _lease) = (held, lease);
                    verified.unlink_content(&digest, &path)
                })
                .await
                .map_err(|_| MediaError::TaskStopped)??;
            }
        }
    }

    pub(crate) async fn owned_acquisition_slot(
        &self,
    ) -> Result<tokio::sync::OwnedSemaphorePermit, MediaError> {
        Arc::clone(&self.owned_acquisitions)
            .acquire_owned()
            .await
            .map_err(|_| MediaError::TaskStopped)
    }
    pub(crate) async fn protected(
        &self,
        digests: Vec<[u8; 32]>,
    ) -> Result<Vec<[u8; 32]>, MediaError> {
        crate::expressions::owned::protected(&self.registry, digests).await
    }

    /// Resolves durable authority before pinning, under the same exclusion as physical retirement.
    pub(crate) async fn capture_owned(
        &self,
        session: &Session,
        id: Uuid,
    ) -> Result<Origin, OutgoingError> {
        let _gate = self.gate.lock().await;
        if session.is_closed() {
            return Err(crate::ClientError::Closed.into());
        }
        let mut origin =
            crate::expressions::owned::load_origin(&self.registry, session.account(), id)
                .await?
                .ok_or(OutgoingError::NotFound)?;
        if session.is_closed() {
            return Err(crate::ClientError::Closed.into());
        }
        origin.pin = Some(Arc::new(self.pins.pin(origin.digest)));
        origin.captured_session = Some(session.inner.root.clone());
        Ok(origin)
    }

    /// Incoming SDK values may carry a live capture; decoded durable values must resolve an existing ref.
    pub(crate) async fn retain_owned(
        &self,
        session: &Session,
        attachments: &mut [OutgoingAttachment],
    ) -> Result<(), OutgoingError> {
        for attachment in attachments {
            let Some(origin) = attachment.owned_gif_origin_mut() else {
                continue;
            };
            if origin.account != session.account() {
                return Err(OutgoingError::NotFound);
            }
            if let Some(pin) = &origin.pin {
                if !self.pins.owns(pin) {
                    return Err(OutgoingError::NotFound);
                }
                let captured = origin
                    .captured_session
                    .as_ref()
                    .ok_or(OutgoingError::NotFound)?;
                if captured.is_cancelled() {
                    return Err(crate::ClientError::Closed.into());
                }
                continue;
            }
            let captured = self.capture_owned(session, origin.gif.id).await?;
            if !origin.matches(&captured) {
                return Err(OutgoingError::InvalidData);
            }
            origin.pin = captured.pin;
            origin.captured_session = captured.captured_session;
        }
        Ok(())
    }

    pub(crate) async fn open_owned(&self, origin: &Origin) -> Result<OwnedReader, MediaError> {
        let permit = Arc::clone(&self.reads)
            .acquire_owned()
            .await
            .map_err(|_| MediaError::TaskStopped)?;
        let pin = origin.pin.clone().ok_or(MediaError::Unavailable)?;
        if !self.pins.owns(&pin) {
            return Err(MediaError::Unavailable);
        }
        let path = self.root.media_content(&origin.digest);
        let digest = origin.digest;
        let size_bytes = origin.gif.size_bytes;
        let verified = self.verified.clone();
        let lease = Arc::clone(&self.lease);
        tokio::task::spawn_blocking(move || {
            if std::fs::symlink_metadata(&path)
                .map_err(|_| MediaError::Unavailable)?
                .file_type()
                .is_symlink()
                || !verified.check(digest, &path)?
            {
                return Err(MediaError::InvalidData);
            }
            let file = File::open(path).map_err(|_| MediaError::Unavailable)?;
            if file.metadata().map_err(|_| MediaError::Filesystem)?.len() != size_bytes {
                return Err(MediaError::InvalidData);
            }
            Ok(OwnedReader {
                file,
                _pin: pin,
                _permit: permit,
                _lease: lease,
            })
        })
        .await
        .map_err(|_| MediaError::TaskStopped)?
    }

    /// Pins exactly the representation acquired by this request; cache invalidation cannot be undone.
    pub(crate) async fn capture_acquired(
        &self,
        session: &Session,
        generation: Generation,
        source: &MediaSource,
        digest: [u8; 32],
    ) -> Result<Arc<super::OwnedMediaPin>, MediaError> {
        let _gate = self.gate.lock().await;
        self.check_acquired(session, generation, source, digest)
            .await?;
        Ok(Arc::new(self.pins.pin(digest)))
    }

    pub(crate) async fn check_acquired(
        &self,
        session: &Session,
        generation: Generation,
        source: &MediaSource,
        digest: [u8; 32],
    ) -> Result<(), MediaError> {
        session.inner.epochs.validate(generation)?;
        match self.reference(session.account(), source).await? {
            Some(reference) if reference.digest == digest && reference.range.is_none() => Ok(()),
            _ => Err(MediaError::Unavailable),
        }
    }

    /// A cache file becomes durable only after its contents and publication directories are synced.
    pub(crate) async fn sync_owned(&self, origin: &Origin) -> Result<(), crate::StorageError> {
        let path = self.root.media_content(&origin.digest);
        let root = self.root.path().to_path_buf();
        let pin = origin
            .pin
            .clone()
            .ok_or(crate::StorageError::InvalidState)?;
        let lease = Arc::clone(&self.lease);
        tokio::task::spawn_blocking(move || {
            let (_pin, _lease) = (pin, lease);
            File::open(&path)?.sync_all()?;
            #[cfg(unix)]
            for directory in [
                path.parent(),
                path.parent().and_then(std::path::Path::parent),
                Some(root.as_path()),
            ] {
                File::open(directory.ok_or(crate::StorageError::InvalidState)?)?.sync_all()?;
            }
            #[cfg(not(unix))]
            let _ = root;
            Ok(())
        })
        .await
        .map_err(|_| crate::StorageError::InvalidState)?
    }

    pub(crate) async fn owned_gate(&self) -> tokio::sync::OwnedMutexGuard<()> {
        Arc::clone(&self.gate).lock_owned().await
    }

    pub(crate) fn owned_filename(title: &str) -> String {
        let title = if title.to_ascii_lowercase().ends_with(".gif") {
            title.to_owned()
        } else {
            format!("{title}.gif")
        };
        super::save_names::safe_name(&title)
    }
}
