//! Authorized complete acquisition and FULL favorite publication; ordinary media policy and storage stay shared.

use super::{
    Origin, OwnedGif, OwnedGifError, OwnedGifSource, persistence,
    saved_sources::{self, SavedSource},
};
use crate::{ExpressionService, ImageFormat, Session, registry::visible_account};
use sha2::{Digest, Sha256};
use std::{io::Cursor, sync::Arc};
use tokio_util::sync::CancellationToken;

impl ExpressionService {
    /// Acquires and validates an uploaded or relayed GIF, then FULL-commits owned favorite storage.
    /// The existing ordinary profile budget is shared across accounts and content is deduplicated.
    /// At 128 owned favorites this refuses a new favorite; no existing favorite is evicted.
    /// Dropping the future cancels acquisition before durable admission. Once accepted by the
    /// FULL writer, the mutation may complete and is reconciled through the library snapshot.
    /// # Errors
    /// Returns source/lifecycle, GIF validation, 100 MiB size, count/capacity, or durable failures.
    pub async fn acquire_owned_gif(
        &self,
        source: OwnedGifSource,
        title: String,
    ) -> Result<OwnedGif, OwnedGifError> {
        if title.len() > 4096 {
            return Err(OwnedGifError::InvalidInput);
        }
        let saved_from = SavedSource::from(&source);
        let source = source.media()?;
        let session = self.session.clone();
        let cancel = CancellationToken::new();
        let _cancel_on_drop = cancel.clone().drop_guard();
        super::run(
            &self.session,
            acquire(session, source, saved_from, title, cancel),
        )
        .await
    }

    /// Changes an already retained owned GIF's favorite reference after a FULL commit.
    /// Removing it leaves confirmed recents, queued/draft uses, other accounts and admitted reads intact.
    /// Repeated removal of an absent identity is harmless; adding needs an existing owned identity.
    /// # Errors
    /// Returns unavailable, favorite-count, account-lifecycle or durable storage failures.
    pub async fn favorite_owned_gif(
        &self,
        id: crate::Uuid,
        favorite: bool,
    ) -> Result<(), OwnedGifError> {
        if id.is_nil() {
            return Err(OwnedGifError::InvalidInput);
        }
        let session = self.session.clone();
        super::run(&self.session, async move {
            let store = &session.client.inner.media;
            let _gate = store.owned_gate().await;
            let epoch = session.inner.epochs.current();
            session.inner.epochs.validate(epoch.generation)?;
            let writer = session.client.inner.registry.writer.clone();
            let changed = session.inner.expression_changes.clone();
            let result = writer
                .write(move |tx| -> Result<(), OwnedGifError> {
                    session.inner.epochs.apply(epoch.generation, || {
                        visible_account(tx, session.account())?;
                        match persistence::origin_in_tx(tx, session.account(), id)? {
                            Some(origin) => {
                                persistence::favorite(tx, &origin, favorite)?;
                                Ok(())
                            }
                            None if !favorite => Ok(()),
                            None => Err(OwnedGifError::Unavailable),
                        }
                    })?
                })
                .await;
            if result.is_ok() {
                changed.send_modify(|revision| *revision = revision.saturating_add(1));
            }
            result
        })
        .await
    }
}

async fn acquire(
    session: Session,
    source: crate::MediaSource,
    saved_from: SavedSource,
    title: String,
    cancel: CancellationToken,
) -> Result<OwnedGif, OwnedGifError> {
    let admission = Arc::new(tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(OwnedGifError::Cancelled),
        result = session.client.inner.media.owned_acquisition_slot() => result?,
    });
    let media = session.media();
    let fetched = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(OwnedGifError::Cancelled),
        result = media.fetch(source.clone()) => result?,
    };
    if fetched.value.range.is_some() {
        return Err(OwnedGifError::Unsupported);
    }
    let size_bytes =
        u64::try_from(fetched.value.bytes.len()).map_err(|_| OwnedGifError::TooLarge)?;
    super::check_size(size_bytes)?;
    let bytes = fetched.value.bytes;
    let inspecting = Arc::clone(&admission);
    let (info, digest) = tokio::task::spawn_blocking(move || {
        // Cancellation of the waiting task must not release the resource bound while this
        // already-started blocking validation still holds the encoded representation.
        let _admission = inspecting;
        let info = crate::images::inspect(&mut Cursor::new(bytes.as_ref()))?;
        let digest: [u8; 32] = Sha256::digest(bytes.as_ref()).into();
        Ok::<_, crate::ImageError>((info, digest))
    })
    .await
    .map_err(|_| crate::MediaError::TaskStopped)??;
    if info.format != ImageFormat::Gif {
        return Err(OwnedGifError::Unsupported);
    }
    let store = &session.client.inner.media;
    let pin = store
        .capture_acquired(&session, fetched.generation, &source, digest)
        .await?;
    let origin = Origin {
        account: session.account(),
        gif: OwnedGif {
            id: new_id()?,
            title,
            size_bytes,
            width: info.width,
            height: info.height,
            animated: info.animated,
        },
        digest,
        pin: Some(pin),
        captured_session: Some(session.inner.root.clone()),
        sources: Vec::new(),
    };
    if cancel.is_cancelled() {
        return Err(OwnedGifError::Cancelled);
    }
    store.sync_owned(&origin).await?;
    // The selected bytes are pinned during maintenance. Other cache/history may be reclaimed,
    // while every previously committed favorite and this exact candidate stays protected.
    let report = session.client.trim_disk().await?;
    if report.pressure {
        return Err(OwnedGifError::Capacity {
            budget_bytes: report.budget_bytes,
            allocated_bytes: report.ordinary_bytes,
        });
    }
    let _gate = store.owned_gate().await;
    store
        .check_acquired(&session, fetched.generation, &source, digest)
        .await?;
    if cancel.is_cancelled() {
        return Err(OwnedGifError::Cancelled);
    }
    let writer = session.client.inner.registry.writer.clone();
    let changed = session.inner.expression_changes.clone();
    let result = writer
        .write(move |tx| {
            session.inner.epochs.apply(fetched.generation, || {
                visible_account(tx, session.account())?;
                let mut saved =
                    persistence::existing_digest(tx, session.account(), &origin.digest)?
                        .unwrap_or_else(|| origin.clone());
                saved.pin.clone_from(&origin.pin);
                saved.captured_session.clone_from(&origin.captured_session);
                saved.remember(saved_from);
                let gif = persistence::favorite(tx, &saved, true)?;
                saved_sources::record(tx, &saved)?;
                Ok(gif)
            })?
        })
        .await;
    if result.is_ok() {
        changed.send_modify(|revision| *revision = revision.saturating_add(1));
    }
    result
}

/// Uses the same OS entropy dependency as outgoing names without enabling another UUID RNG.
fn new_id() -> Result<crate::Uuid, OwnedGifError> {
    let mut entropy = [0_u8; 16];
    getrandom::fill(&mut entropy).map_err(|_| {
        crate::StorageError::Io(std::io::Error::other(
            "owned GIF identity entropy unavailable",
        ))
    })?;
    Ok(uuid::Builder::from_random_bytes(entropy).into_uuid())
}
