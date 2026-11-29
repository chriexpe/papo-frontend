//! Revocable media capabilities and credential-separated fetching; immutable files and refs live below.

use super::{
    MediaData, MediaError, MediaSource,
    download::{denied, download},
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

    /// Returns a scoped cached representation or fetches it. Disk first: without `refresh`, a
    /// representation this account already holds answers at once and takes no fetch slot; only
    /// a download does. `refresh` revalidates what is already shown (a server icon, a mutable
    /// avatar) on its own admission, never a picture's fetch slot; revision changes use a
    /// different key and always fetch unconditionally.
    /// # Errors
    /// Returns lifecycle, backend/provider, size, filesystem or rebuildable storage failures.
    pub async fn fetch(
        &self,
        source: MediaSource,
        refresh: bool,
    ) -> Result<Generated<MediaData>, MediaError> {
        self.run(move |session, epoch| async move {
            let store = &session.client.inner.media;
            // Disk first: a held representation never waits behind a download.
            if !refresh
                && let Some((_, value)) = store
                    .cached_reference(&session, &epoch, &source, true)
                    .await?
            {
                return Ok(Generated {
                    generation: epoch.generation,
                    value,
                });
            }
            // An emoji is never downloaded on its own: its image comes with the catalog's listing.
            if !refresh && matches!(source, MediaSource::Emoji { .. }) {
                return missing_emoji(&session, &epoch, &source).await;
            }
            let admission = store.admit(refresh).await?;
            // Read again under the admission: a fetch of the same source may have landed while
            // this one waited.
            let previous = match store
                .cached_reference(&session, &epoch, &source, true)
                .await?
            {
                Some((reference, value)) => {
                    if !refresh {
                        return Ok(Generated {
                            generation: epoch.generation,
                            value,
                        });
                    }
                    Some(reference)
                }
                None => None,
            };
            if previous.is_none() && matches!(source, MediaSource::Emoji { .. }) {
                // Listing for the image waits on no fetch slot.
                drop(admission);
                return missing_emoji(&session, &epoch, &source).await;
            }
            let mut response = match download(&session, &epoch, &source, previous.as_ref()).await {
                Ok(response) => response,
                Err(error) => {
                    if denied(&error) {
                        store
                            .revoke_denied(&session, epoch.generation, &source)
                            .await?;
                    }
                    return Err(error);
                }
            };
            session.inner.epochs.validate(epoch.generation)?;
            if response.status == 304 {
                let (_, value) = store
                    .cached_reference(&session, &epoch, &source, false)
                    .await?
                    .ok_or(MediaError::Unavailable)?;
                return Ok(Generated {
                    generation: epoch.generation,
                    value,
                });
            }
            let _gate = Arc::clone(&store.gate).lock_owned().await;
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
            Ok(Generated {
                generation: epoch.generation,
                value: MediaData {
                    bytes,
                    content_type,
                    range,
                },
            })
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
