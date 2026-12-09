//! Metadata-only expression lists and availability projection; core owns persistence/catalog and clients own pickers.

use papo_sdk::{
    ExpressionError, ExpressionFault, ExpressionSnapshot, ExpressionUpdate, Gif, MediaSource,
    OwnedGif, RecentGif, Session, Sticker,
};
use std::sync::Arc;

/// Stable source identity, independent of translated labels or client widget state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpressionId {
    /// Provider GIF identity.
    Gif(String),
    /// SDK-owned GIF identity, resolved only by the exact account's expression/media service.
    OwnedGif(papo_sdk::Uuid),
    /// Server emoji/sticker UUID.
    Sticker(papo_sdk::Uuid),
}
/// One picker-ready metadata entry. Image bytes always come from the account media service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpressionItem {
    /// Stable identity, never inferred from a display name.
    pub id: ExpressionId,
    /// Saved provider/owned GIF title or last saved server sticker name.
    pub name: String,
    /// GIF encoded source; sticker sources resolve through the current emoji metadata page by ID.
    pub media: Option<MediaSource>,
    /// Original provider metadata for staging this exact saved GIF through the durable sender.
    /// The picker must not reconstruct it from a preview URL or a translated title.
    pub gif: Option<Gif>,
    /// Original owned-GIF identity for selecting an ordinary attachment; no file path or digest.
    pub owned_gif: Option<OwnedGif>,
}
/// Durable expression presentation without native picker, decoder or animation ownership.
#[derive(Clone, Default)]
pub struct ExpressionLibraryView {
    /// Saved GIFs and stickers in their respective durable newest-first order.
    pub favorites: Vec<ExpressionItem>,
    /// Confirmed sent GIFs, newest first; selection/Failed/Unknown do not appear.
    pub recents: Vec<ExpressionItem>,
    /// The account's emoji use (reactions and messages), most used first.
    pub emoji_usage: Vec<(String, u64)>,
}
/// Coalesced view image, durable fault or revocation.
#[derive(Clone)]
pub enum ExpressionLibraryUpdate {
    /// Complete accepted metadata projection.
    Reset(Arc<ExpressionLibraryView>),
    /// Independent durable library failure; live-provider availability is reported by catalog calls.
    Fault(ExpressionFault),
    /// Account capability was revoked.
    Closed,
}
/// Account-owned observable projection of the shared expression library.
#[derive(Clone)]
pub struct ExpressionLibraryService {
    session: Session,
}
impl ExpressionLibraryService {
    /// Binds the projection to one revocable account capability.
    #[must_use]
    pub fn new(session: Session) -> Self {
        Self { session }
    }
    /// Subscribes to committed library images; clients may coalesce intermediate updates.
    /// # Errors
    /// Returns account revocation or initial durable/executor failures.
    pub async fn subscribe(&self) -> Result<ExpressionLibrarySubscription, ExpressionError> {
        let updates = self.session.expressions().subscribe().await?;
        let baseline = project(&updates.borrow());
        Ok(ExpressionLibrarySubscription { baseline, updates })
    }
}
/// Atomic baseline plus coalesced subsequent expression changes.
pub struct ExpressionLibrarySubscription {
    /// Initial accepted view or typed fault/closure.
    pub baseline: ExpressionLibraryUpdate,
    updates: tokio::sync::watch::Receiver<ExpressionUpdate>,
}
impl ExpressionLibrarySubscription {
    /// Waits for the next coalesced view. A closed account always yields Closed.
    pub async fn next(&mut self) -> ExpressionLibraryUpdate {
        if self.updates.changed().await.is_err() {
            return ExpressionLibraryUpdate::Closed;
        }
        project(&self.updates.borrow_and_update())
    }
}
fn gif(value: &Gif) -> ExpressionItem {
    ExpressionItem {
        id: ExpressionId::Gif(value.id.clone()),
        name: value.title.clone(),
        media: Some(MediaSource::External(value.url.clone())),
        gif: Some(value.clone()),
        owned_gif: None,
    }
}
fn sticker(value: &Sticker) -> ExpressionItem {
    ExpressionItem {
        id: ExpressionId::Sticker(value.id),
        name: value.name.clone(),
        media: None,
        gif: None,
        owned_gif: None,
    }
}
fn owned_gif(value: &OwnedGif) -> ExpressionItem {
    ExpressionItem {
        id: ExpressionId::OwnedGif(value.id),
        name: value.title.clone(),
        media: Some(MediaSource::OwnedGif(value.id)),
        gif: None,
        owned_gif: Some(value.clone()),
    }
}
fn view(snapshot: &ExpressionSnapshot) -> ExpressionLibraryView {
    ExpressionLibraryView {
        favorites: snapshot
            .favorite_gifs
            .iter()
            .map(gif)
            .chain(snapshot.favorite_owned_gifs.iter().map(owned_gif))
            .chain(snapshot.favorite_stickers.iter().map(sticker))
            .collect(),
        recents: snapshot
            .recents
            .iter()
            .map(|recent| match recent {
                RecentGif::Provider(value) => gif(value),
                RecentGif::Owned(value) => owned_gif(value),
            })
            .collect(),
        emoji_usage: snapshot.emoji_usage.clone(),
    }
}
fn project(update: &ExpressionUpdate) -> ExpressionLibraryUpdate {
    match update {
        ExpressionUpdate::Ready(snapshot) => {
            ExpressionLibraryUpdate::Reset(Arc::new(view(snapshot)))
        }
        ExpressionUpdate::Fault(fault) => ExpressionLibraryUpdate::Fault(*fault),
        _ => ExpressionLibraryUpdate::Closed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_and_provider_recents_keep_distinct_identity_and_shared_order() {
        let provider = Gif {
            id: "provider".into(),
            url: "https://example.invalid/provider.gif".into(),
            page_url: "https://example.invalid/provider".into(),
            ..Default::default()
        };
        let owned = OwnedGif {
            id: papo_sdk::Uuid::from_u128(1),
            title: "private.gif".into(),
            size_bytes: 35,
            width: 1,
            height: 1,
            animated: false,
        };
        let snapshot = ExpressionSnapshot {
            favorite_owned_gifs: vec![owned.clone()],
            recent_gifs: vec![provider.clone()],
            recents: vec![
                RecentGif::Owned(owned.clone()),
                RecentGif::Provider(provider.clone()),
            ],
            ..Default::default()
        };
        let projected = view(&snapshot);
        assert_eq!(
            projected.favorites[0].media,
            Some(MediaSource::OwnedGif(owned.id))
        );
        assert!(projected.favorites[0].gif.is_none());
        assert_eq!(projected.favorites[0].owned_gif, Some(owned.clone()));
        assert_eq!(projected.recents[0].id, ExpressionId::OwnedGif(owned.id));
        assert_eq!(
            projected.recents[1].id,
            ExpressionId::Gif(provider.id.clone())
        );
        assert_eq!(projected.recents[1].gif, Some(provider));
    }
}
