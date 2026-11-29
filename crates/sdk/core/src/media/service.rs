//! Revocable media capabilities and credential-separated fetching; immutable files and refs live below.

use super::{
    MediaData, MediaError, MediaSource,
    download::{denied, download},
    flights::{self, Flight, Joined},
    index::Reference,
};
use crate::{Generated, Session, generation::Epoch};
use std::sync::Arc;

/// Account-scoped encoded media service. No API accepts a local digest as proof of access.
#[derive(Clone)]
pub struct MediaService {
    pub(super) session: Session,
}

impl Session {
    /// Gets this account's media capability. Existing handles are revoked on account replacement.
    #[must_use]
    pub fn media(&self) -> MediaService {
        MediaService {
            session: self.clone(),
        }
    }
}

impl MediaService {
    /// Reads only this account's previously authorized reference, without network access.
    /// # Errors
    /// Returns unavailable, damaged content/index, or revoked/stale session failures.
    pub async fn cached(&self, source: MediaSource) -> Result<Generated<MediaData>, MediaError> {
        self.run(move |session, epoch| async move {
            let store = &session.client.inner.media;
            let (_, value) = store
                .cached_reference(&session, &epoch, &source, false)
                .await?
                .ok_or(MediaError::Unavailable)?;
            session.inner.epochs.validate(epoch.generation)?;
            Ok(Generated {
                generation: epoch.generation,
                value,
            })
        })
        .await
    }

    /// Returns a scoped cached representation or fetches it. `refresh` revalidates mutable avatars;
    /// revision changes use a different key and always fetch unconditionally.
    ///
    /// The disk answers first: a held representation never waits for a fetch slot. A missing one
    /// joins the download already running for it, or starts one, which alone takes a slot.
    /// Dropping the returned future stops this request waiting at once; the download stops once
    /// no request waits on it.
    /// # Errors
    /// Returns lifecycle, backend/provider, size, filesystem or rebuildable storage failures.
    pub async fn fetch(
        &self,
        source: MediaSource,
        refresh: bool,
    ) -> Result<Generated<MediaData>, MediaError> {
        let caller = tokio_util::sync::CancellationToken::new();
        let _dropped = caller.clone().drop_guard();
        self.run(move |session, epoch| async move {
            let store = &session.client.inner.media;
            let mut refresh = refresh;
            loop {
                let previous = match store
                    .cached_reference(&session, &epoch, &source, true)
                    .await?
                {
                    Some((_, value)) if !refresh => {
                        return Ok(Generated {
                            generation: epoch.generation,
                            value,
                        });
                    }
                    Some((reference, _)) => Some(reference),
                    None => None,
                };
                if previous.is_none() && matches!(source, MediaSource::Emoji { .. }) {
                    return missing_emoji(&session, &epoch, &source).await;
                }
                let waiting =
                    match store
                        .flights
                        .join(session.account(), epoch.generation, &source)?
                    {
                        Joined::Waiting(waiting) => waiting,
                        Joined::Started(flight, waiting) => {
                            let token = session.inner.tasks.token();
                            let (session, epoch, source) =
                                (session.clone(), epoch.clone(), source.clone());
                            tokio::spawn(async move {
                                let _token = token;
                                fly(&session, &epoch, &source, previous, flight).await;
                            });
                            waiting
                        }
                    };
                let landed = tokio::select! {
                    biased;
                    () = caller.cancelled() => return Err(MediaError::TaskStopped),
                    landed = flights::landed(waiting) => landed,
                };
                match landed {
                    Some(outcome) => {
                        return outcome.map(|value| Generated {
                            generation: epoch.generation,
                            value,
                        });
                    }
                    // Invalidated or let go before it landed: whatever the disk holds now is
                    // newer than what this request was refreshing.
                    None => refresh = false,
                }
            }
        })
        .await
    }

    /// Collects unreferenced encoded files after the 24-hour recovery grace period.
    /// # Errors
    /// Returns revoked session or filesystem/index failures.
    pub async fn collect_orphans(&self) -> Result<(), MediaError> {
        self.run(|session, _epoch| async move {
            session
                .client
                .inner
                .media
                .collect(std::time::Duration::from_hours(24))
                .await
        })
        .await
    }

    /// Retires this account's encoded cache refs; other accounts' shared bytes remain protected.
    /// Credentials, durable drafts/operations, favorites and exported files are unaffected.
    /// # Errors
    /// Returns revoked session, index or filesystem failure. Subsequent fetches may refill the cache.
    pub async fn clear_cache(&self) -> Result<(), MediaError> {
        self.run(|session, _epoch| async move {
            session
                .client
                .inner
                .media
                .clear_refs(session.account())
                .await
        })
        .await
    }

    pub(super) async fn run<T, F, Fut>(&self, action: F) -> Result<T, MediaError>
    where
        T: Send + 'static,
        F: FnOnce(Session, Epoch) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<T, MediaError>> + Send + 'static,
    {
        let session = self.session.clone();
        let token = session.inner.tasks.token();
        self.session
            .client
            .dispatch(async move {
                let task = tokio::spawn(async move {
                    let _token = token;
                    let epoch = session.inner.epochs.current();
                    session.inner.epochs.validate(epoch.generation)?;
                    // An admitted file/index commit retains its task and gate if its caller is canceled.
                    action(session, epoch).await
                });
                Ok(task
                    .await
                    .map_err(|_| MediaError::TaskStopped)
                    .and_then(std::convert::identity))
            })
            .await?
    }
}

/// Downloads `source` for `flight` and lands the outcome. It waits for a fetch slot and
/// downloads only while a request waits on it; once the bytes are in, they are stored and
/// landed under the media gate, if the flight is still registered then.
async fn fly(
    session: &Session,
    epoch: &Epoch,
    source: &MediaSource,
    previous: Option<Reference>,
    flight: Flight,
) {
    let store = &session.client.inner.media;
    let admission = tokio::select! {
        biased;
        () = flight.unwanted() => return,
        admission = Arc::clone(&store.fetches).acquire_owned() => admission,
    };
    // The slot is held until the bytes are stored, so the downloaded bodies waiting for the
    // media gate stay as few as the slots.
    let Ok(_admission) = admission else {
        return flight.land(Err(MediaError::TaskStopped));
    };
    let downloaded = tokio::select! {
        biased;
        () = flight.unwanted() => return,
        downloaded = download(session, epoch, source, previous.as_ref()) => downloaded,
    };
    let response = match downloaded {
        Ok(response) => response,
        Err(error) => {
            let denial = denied(&error);
            flight.land(Err(error));
            // Revoked after landing, so the denial reaches the waiters instead of a retry.
            // A revocation a newer connection superseded is no disk fault.
            if denial
                && let Err(failure) = store.revoke_denied(session, epoch.generation, source).await
                && !matches!(failure, MediaError::Session(_))
            {
                session
                    .client
                    .inner
                    .disk_status
                    .send_replace(crate::DiskStatus::Fault(crate::DiskFault::Media));
            }
            return;
        }
    };
    if response.status == 304 {
        let held = store
            .cached_reference(session, epoch, source, false)
            .await
            .and_then(|held| held.map(|(_, value)| value).ok_or(MediaError::Unavailable));
        return flight.land(held);
    }
    let _gate = Arc::clone(&store.gate).lock_owned().await;
    if !flight.is_current() {
        return;
    }
    let stored = store_download(session, epoch, source.clone(), response).await;
    flight.land(stored);
}

/// Installs a downloaded representation and grants it to the account. Call it under the media
/// gate.
async fn store_download(
    session: &Session,
    epoch: &Epoch,
    source: MediaSource,
    mut response: papo_api::media::MediaResponse,
) -> Result<MediaData, MediaError> {
    let store = &session.client.inner.media;
    session.inner.epochs.validate(epoch.generation)?;
    let range = super::ranges::normalize(&source, &mut response)?;
    let bytes: Arc<[u8]> = response.bytes.into();
    let digest = store.install(Arc::clone(&bytes)).await?;
    let text = |name| {
        response
            .headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    let content_type = text(reqwest::header::CONTENT_TYPE);
    store
        .grant(
            session.clone(),
            epoch.generation,
            source,
            Reference {
                digest,
                content_type: content_type.clone(),
                etag: text(reqwest::header::ETAG),
                modified: text(reqwest::header::LAST_MODIFIED),
                range,
            },
        )
        .await?;
    session.inner.epochs.validate(epoch.generation)?;
    Ok(MediaData {
        bytes,
        content_type,
        range,
    })
}

/// An emoji image the store lacks: it has no route of its own, only the server's list carries
/// it, so list again (throttled, `emoji_catalog`) and look once more, also when another listing
/// may have stored it meanwhile.
async fn missing_emoji(
    session: &Session,
    epoch: &Epoch,
    source: &MediaSource,
) -> Result<Generated<MediaData>, MediaError> {
    crate::emoji_catalog::refresh_for_missing_image(session, source).await;
    let (_, value) = session
        .client
        .inner
        .media
        .cached_reference(session, epoch, source, false)
        .await?
        .ok_or(MediaError::Unavailable)?;
    session.inner.epochs.validate(epoch.generation)?;
    Ok(Generated {
        generation: epoch.generation,
        value,
    })
}

impl super::MediaStore {
    pub(super) async fn revoke_denied(
        &self,
        session: &Session,
        generation: crate::Generation,
        source: &MediaSource,
    ) -> Result<(), MediaError> {
        let _gate = self.gate.lock().await;
        session.inner.epochs.validate(generation)?;
        self.revoke_family(session, generation, source).await
    }
}
