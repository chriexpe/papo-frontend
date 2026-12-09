//! Rebuildable reference grants and physical-file LRU; network authorization belongs to `MediaService`.

use super::{MediaError, MediaSource, MediaStore};
use crate::{AccountId, Session, storage_worker::WorkerError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Reference {
    pub digest: [u8; 32],
    pub content_type: Option<String>,
    #[serde(default)]
    pub range: Option<super::MediaRange>,
}

pub(super) fn initialize(connection: &mut Connection) -> Result<(), WorkerError> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == 1 {
        for query in [
            "SELECT digest,last_used FROM files LIMIT 0",
            "SELECT account,source,digest,metadata FROM refs LIMIT 0",
            "SELECT account,channel,opened_order FROM history_access LIMIT 0",
        ] {
            connection
                .prepare(query)
                .map_err(|_| WorkerError::IntegrityCheckFailed)?;
        }
        return Ok(());
    }
    if version != 0 {
        return Err(WorkerError::IntegrityCheckFailed);
    }
    let tables: i64 = connection.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='table'",
        [],
        |row| row.get(0),
    )?;
    if tables != 0 {
        return Err(WorkerError::IntegrityCheckFailed);
    }
    connection.execute_batch(
        "CREATE TABLE files(digest BLOB PRIMARY KEY CHECK(length(digest)=32),last_used INTEGER NOT NULL);
         CREATE TABLE refs(account BLOB NOT NULL,source BLOB NOT NULL,digest BLOB NOT NULL REFERENCES files(digest),metadata BLOB NOT NULL,PRIMARY KEY(account,source));
         CREATE INDEX refs_digest ON refs(digest);
         CREATE INDEX files_lru ON files(last_used,digest);
         CREATE TABLE history_access(account BLOB NOT NULL,channel BLOB NOT NULL,opened_order INTEGER NOT NULL,PRIMARY KEY(account,channel));
         CREATE INDEX history_access_order ON history_access(opened_order);
         PRAGMA user_version=1;"
    )?;
    Ok(())
}

pub(super) fn account_key(account: AccountId) -> Vec<u8> {
    [
        account.server().as_bytes().as_slice(),
        account.user().as_bytes().as_slice(),
    ]
    .concat()
}

pub(super) fn source_key(source: &MediaSource) -> Result<Vec<u8>, MediaError> {
    serde_json::to_vec(source).map_err(|_| MediaError::InvalidData)
}

impl MediaStore {
    /// An avatar changed (a person's, as the gateway said, or a webhook's this session set):
    /// the held one is let go, and whoever shows it reads it again. `avatar` is a
    /// [`MediaSource::UserAvatar`] or a [`MediaSource::WebhookAvatar`].
    pub(crate) async fn invalidate_avatar(
        &self,
        session: &Session,
        avatar: MediaSource,
    ) -> Result<(), MediaError> {
        let _gate = self.gate.lock().await;
        // A removal grants nothing, so a newer connection does not undo it.
        let removed = self.remove_reference(session, None, &avatar).await;
        // The event invalidates an in-flight profile even for a first avatar or if
        // removing the rebuildable reference fails. A successful deletion already rang.
        if !matches!(removed, Ok(true)) {
            ring(announcer(session, &avatar).as_ref());
        }
        removed.map(|_| ())
    }
    pub(crate) async fn opened(
        &self,
        account: AccountId,
        channel: crate::Uuid,
    ) -> Result<(), MediaError> {
        let account = account_key(account);
        self.writer
            .cache_write(move |tx| -> Result<(), MediaError> {
                tx.execute(
                    "INSERT INTO history_access(account,channel,opened_order)
                     VALUES(?1,?2,(SELECT coalesce(max(opened_order),0)+1
                     FROM history_access))
                     ON CONFLICT(account,channel)
                     DO UPDATE SET opened_order=excluded.opened_order",
                    params![account, channel.as_bytes()],
                )?;
                Ok(())
            })
            .await
    }
    pub(crate) async fn last_opened(
        &self,
        account: AccountId,
        channel: crate::Uuid,
    ) -> Result<i64, MediaError> {
        let account = account_key(account);
        self.writer
            .cache_write(move |tx| -> Result<i64, MediaError> {
                Ok(tx
                    .query_row(
                        "SELECT opened_order FROM history_access WHERE account=?1 AND channel=?2",
                        params![account, channel.as_bytes()],
                        |row| row.get(0),
                    )
                    .optional()?
                    .unwrap_or(0))
            })
            .await
    }
    /// Removes `source`'s reference for this account, at `generation`. Call it under the media
    /// gate.
    pub(super) async fn revoke_current(
        &self,
        session: &Session,
        generation: crate::Generation,
        source: &MediaSource,
    ) -> Result<(), MediaError> {
        self.remove_reference(session, Some(generation), source)
            .await
            .map(|_| ())
    }

    /// Removes `source`'s reference for this account, fenced by `generation` when given; whoever
    /// shows it hears of it in the same write. Returns whether one was held.
    async fn remove_reference(
        &self,
        session: &Session,
        generation: Option<crate::Generation>,
        source: &MediaSource,
    ) -> Result<bool, MediaError> {
        self.flights
            .end(session.account(), |flying| flying == source);
        let account = account_key(session.account());
        let key = source_key(source)?;
        let owner = session.clone();
        let listeners = announcer(session, source);
        self.writer
            .cache_write(move |tx| {
                let remove = || -> Result<bool, MediaError> {
                    let removed = tx.execute(
                        "DELETE FROM refs WHERE account=?1 AND source=?2",
                        params![account, key],
                    )?;
                    if removed > 0 {
                        ring(listeners.as_ref());
                    }
                    Ok(removed > 0)
                };
                match generation {
                    Some(generation) => owner.inner.epochs.apply(generation, remove)?,
                    None => remove(),
                }
            })
            .await
    }

    pub(super) async fn revoke_family(
        &self,
        session: &Session,
        generation: crate::Generation,
        source: &MediaSource,
    ) -> Result<(), MediaError> {
        let source = match source {
            MediaSource::Range { source, .. } => source.as_ref(),
            source => source,
        };
        let mut sources = vec![source.clone()];
        match source {
            MediaSource::Attachment(id) => sources.push(MediaSource::Thumbnail(*id)),
            MediaSource::Thumbnail(id) => sources.push(MediaSource::Attachment(*id)),
            _ => {}
        }
        self.flights.end(session.account(), |flying| {
            let whole = match flying {
                MediaSource::Range { source, .. } => source.as_ref(),
                flying => flying,
            };
            sources.contains(whole)
        });
        let account = account_key(session.account());
        for source in &sources {
            let listeners = announcer(session, source);
            let source = source_key(source)?;
            loop {
                let account = account.clone();
                let source = source.clone();
                let session = session.clone();
                let listeners = listeners.clone();
                let changed = self
                    .writer
                    .cache_write(move |tx| -> Result<_, MediaError> {
                        session
                            .inner
                            .epochs
                            .apply(generation, || -> Result<_, MediaError> {
                                let changed = tx.execute(
                                    "DELETE FROM refs WHERE rowid IN (
                                SELECT rowid FROM refs WHERE account=?1
                                AND (source=?2 OR
                                     json_extract(source,'$.Range.source')=CAST(?2 AS TEXT))
                                LIMIT 100)",
                                    params![account, source],
                                )?;
                                if changed > 0 {
                                    ring(listeners.as_ref());
                                }
                                Ok(changed)
                            })?
                    })
                    .await?;
                if changed == 0 {
                    break;
                }
            }
        }
        Ok(())
    }

    pub(super) async fn reference(
        &self,
        account: AccountId,
        source: &MediaSource,
    ) -> Result<Option<Reference>, MediaError> {
        if let MediaSource::OwnedGif(id) = source {
            return crate::expressions::owned::load_origin(&self.registry, account, *id)
                .await
                .map(|origin| {
                    origin.map(|origin| Reference {
                        digest: origin.digest,
                        content_type: Some("image/gif".into()),
                        range: None,
                    })
                })
                .map_err(|error| match error {
                    crate::OutgoingError::Storage(error) => error.into(),
                    crate::OutgoingError::Session(error) => error.into(),
                    _ => MediaError::InvalidData,
                });
        }
        let account = account_key(account);
        let source = source_key(source)?;
        self.writer
            .cache_write(move |tx| {
                let bytes: Option<(Vec<u8>, Vec<u8>)> = tx
                    .query_row(
                        "SELECT refs.digest,metadata
                     FROM refs
                     JOIN files ON files.digest=refs.digest
                     WHERE account=?1
                     AND source=?2",
                        params![account, source],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                bytes
                    .map(|(digest, bytes)| {
                        let reference: Reference =
                            serde_json::from_slice(&bytes).map_err(|_| MediaError::InvalidData)?;
                        if digest != reference.digest {
                            return Err(MediaError::InvalidData);
                        }
                        Ok(reference)
                    })
                    .transpose()
            })
            .await
    }

    pub(super) async fn grant(
        &self,
        session: Session,
        generation: crate::Generation,
        source: MediaSource,
        reference: Reference,
    ) -> Result<(), MediaError> {
        let account = account_key(session.account());
        let listeners = announcer(&session, &source);
        let source = source_key(&source)?;
        let metadata = serde_json::to_vec(&reference).map_err(|_| MediaError::InvalidData)?;
        self.writer
            .cache_write(move |tx| {
                session
                    .inner
                    .epochs
                    .apply(generation, || -> Result<(), MediaError> {
                        let order: i64 = tx.query_row(
                            "SELECT coalesce(max(last_used),0)+1 FROM files",
                            [],
                            |row| row.get(0),
                        )?;
                        tx.execute(
                            "INSERT INTO files(digest,last_used)
                     VALUES(?1,?2)
                     ON CONFLICT(digest)
                     DO UPDATE SET last_used=excluded.last_used",
                            params![reference.digest.as_slice(), order],
                        )?;
                        let previous: Option<Vec<u8>> = tx
                            .query_row(
                                "SELECT digest FROM refs WHERE account=?1 AND source=?2",
                                params![account, source],
                                |row| row.get(0),
                            )
                            .optional()?;
                        // The same bytes again leave the reference (and a read checking it) as
                        // they were, and change nothing anyone shows.
                        if previous.as_deref() == Some(reference.digest.as_slice()) {
                            return Ok(());
                        }
                        tx.execute(
                            "INSERT INTO refs(account,source,digest,metadata)
                     VALUES(?1,?2,?3,?4)
                     ON CONFLICT(account,source)
                     DO UPDATE SET digest=excluded.digest,metadata=excluded.metadata",
                            params![account, source, reference.digest.as_slice(), metadata],
                        )?;
                        ring(listeners.as_ref());
                        Ok(())
                    })?
            })
            .await
    }

    #[cfg(test)]
    pub(super) async fn touch(&self, digest: [u8; 32]) -> Result<(), MediaError> {
        self.writer
            .cache_write(move |tx| {
                tx.execute(
                    "UPDATE files SET last_used=(SELECT coalesce(max(last_used),0)+1
                     FROM files)
                     WHERE digest=?1",
                    [digest.as_slice()],
                )?;
                Ok(())
            })
            .await
    }
}

/// Who hears that a picture reads differently, and which picture.
#[derive(Clone)]
struct Announcer {
    count: tokio::sync::watch::Sender<u64>,
    changed: tokio::sync::broadcast::Sender<MediaSource>,
    source: MediaSource,
}

/// Who hears that `source` reads differently: `session`'s changes, for a picture that changes
/// under one key ([`MediaSource::changes_in_place`]).
fn announcer(session: &Session, source: &MediaSource) -> Option<Announcer> {
    source.changes_in_place().then(|| Announcer {
        count: session.inner.media_changes.clone(),
        changed: session.inner.media_changed.clone(),
        source: source.clone(),
    })
}

/// Tells whoever listens; called inside the write that made the change, so no cancellation falls
/// between the two.
fn ring(listeners: Option<&Announcer>) {
    if let Some(listeners) = listeners {
        listeners
            .count
            .send_modify(|count| *count = count.wrapping_add(1));
        // No receiver is no one to tell.
        let _ = listeners.changed.send(listeners.source.clone());
    }
}
