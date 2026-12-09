//! Durable account expression metadata and optional catalog access; outgoing owns dispatch and confirmed transitions.

mod catalog;
pub(crate) mod owned;
mod persistence;
mod subscription;
pub use subscription::{ExpressionFault, ExpressionUpdate};
#[cfg(test)]
mod tests;

use crate::{ClientError, Session, StorageError};
use serde::{Deserialize, Serialize};

pub use catalog::{CatalogPage, GiphyConfig};
pub use owned::{MAX_OWNED_GIF_FAVORITES, OwnedGif, OwnedGifError, OwnedGifSource, RecentGif};

/// Stable saved GIF metadata. Encoded bytes use the shared media store.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gif {
    /// Provider's stable opaque ID.
    pub id: String,
    /// Original HTTPS GIF URL.
    pub url: String,
    /// Provider attribution page.
    pub page_url: String,
    /// Provider title metadata, never used as an identifier.
    pub title: String,
    /// The original's width and height in pixels; zero when the provider didn't say (a GIF
    /// saved before sizes were kept).
    #[serde(default)]
    pub width: u32,
    /// See [`Gif::width`].
    #[serde(default)]
    pub height: u32,
    /// A smaller rendition for grids: GIPHY's `fixed_width`, 200 pixels wide. Empty when the
    /// provider sent none; the original stands in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preview_url: String,
    /// The preview's width and height in pixels; zero without one.
    #[serde(default)]
    pub preview_width: u32,
    /// See [`Gif::preview_width`].
    #[serde(default)]
    pub preview_height: u32,
}

impl Gif {
    pub(crate) fn validate(&self) -> Result<(), ExpressionError> {
        if self.id.is_empty() || self.id.len() > 256 || self.title.len() > 4096 {
            return Err(ExpressionError::InvalidData);
        }
        let preview = (!self.preview_url.is_empty()).then_some(&self.preview_url);
        for raw in [&self.url, &self.page_url].into_iter().chain(preview) {
            let url = url::Url::parse(raw).map_err(|_| ExpressionError::InvalidData)?;
            if raw.len() > 8192
                || url.scheme() != "https"
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err(ExpressionError::InvalidData);
            }
        }
        Ok(())
    }
    /// Stages an ordinary durable-queue payload. Selection never records a recent.
    /// # Errors
    /// Returns invalid metadata; the server remains responsible for message acceptance.
    pub fn message(&self) -> Result<crate::OutgoingMessage, ExpressionError> {
        self.validate()?;
        Ok(crate::OutgoingMessage {
            content: self.url.clone(),
            gif: Some(self.clone()),
            ..crate::OutgoingMessage::default()
        })
    }
}

/// A stable server sticker identity/name, without retained image bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sticker {
    /// Server emoji UUID.
    pub id: crate::Uuid,
    /// Last confirmed or explicitly saved name.
    pub name: String,
}

/// Durable expression metadata, isolated by account and bounded independently of media bytes.
#[derive(Clone, Default)]
pub struct ExpressionSnapshot {
    /// At most 128 saved GIFs, newest favorite first.
    pub favorite_gifs: Vec<Gif>,
    /// At most 128 explicitly retained owned GIFs, newest favorite first.
    pub favorite_owned_gifs: Vec<OwnedGif>,
    /// Provider entries from the combined 64-entry confirmed recent history.
    pub recent_gifs: Vec<Gif>,
    /// Combined provider and owned GIF history, at most 64, most recently confirmed first.
    pub recents: Vec<RecentGif>,
    /// At most 128 saved server sticker identities.
    pub favorite_stickers: Vec<Sticker>,
    /// The account's emoji use, at most 256 entries, most used first: confirmed reactions and
    /// the emoji of confirmed messages, a custom emoji by its ID, a Unicode one by its glyph.
    pub emoji_usage: Vec<(String, u64)>,
}

/// Catalog and durable-library failures without provider text, URLs or credentials.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ExpressionError {
    /// Live catalog is not configured; saved library access remains available.
    #[error("expression catalog unavailable")]
    Unavailable,
    /// Invalid metadata, query or provider response.
    #[error("invalid expression data")]
    InvalidData,
    /// Provider request was rate limited.
    #[error("expression catalog rate limited")]
    RateLimited,
    /// Durable metadata failed.
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// Account revoked or request generation superseded.
    #[error(transparent)]
    Session(#[from] ClientError),
}
impl From<crate::storage_worker::WorkerError> for ExpressionError {
    fn from(error: crate::storage_worker::WorkerError) -> Self {
        Self::Storage(error.into())
    }
}
impl From<rusqlite::Error> for ExpressionError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.into())
    }
}

/// Account-owned expression library; contains no independent send path or image cache.
#[derive(Clone)]
pub struct ExpressionService {
    session: Session,
}
impl Session {
    /// Gets durable expression metadata and optional live catalog access.
    #[must_use]
    pub fn expressions(&self) -> ExpressionService {
        ExpressionService {
            session: self.clone(),
        }
    }
}
impl ExpressionService {
    /// Loads favorites, confirmed recents and reaction usage, including offline and without a provider key.
    /// # Errors
    /// Returns revoked account or durable storage failure.
    pub async fn snapshot(&self) -> Result<ExpressionSnapshot, ExpressionError> {
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move {
                let epoch = session.inner.epochs.current();
                let result = persistence::snapshot(session.clone()).await;
                session.inner.epochs.validate(epoch.generation)?;
                Ok(result)
            })
            .await?
    }
    /// Saves/removes a GIF favorite after FULL commit; selection does not affect recents.
    /// # Errors
    /// Returns invalid metadata, account revocation or durable failures.
    pub async fn favorite_gif(&self, gif: Gif, favorite: bool) -> Result<(), ExpressionError> {
        gif.validate()?;
        self.favorite(
            "gif",
            gif.id.clone(),
            serde_json::to_vec(&gif).map_err(|_| ExpressionError::InvalidData)?,
            favorite,
        )
        .await
    }
    /// Saves/removes a stable server sticker favorite after FULL commit.
    /// # Errors
    /// Returns invalid name, account revocation or durable failures.
    pub async fn favorite_sticker(
        &self,
        sticker: Sticker,
        favorite: bool,
    ) -> Result<(), ExpressionError> {
        if sticker.name.is_empty() || sticker.name.len() > 256 {
            return Err(ExpressionError::InvalidData);
        }
        self.favorite(
            "sticker",
            sticker.id.to_string(),
            serde_json::to_vec(&sticker).map_err(|_| ExpressionError::InvalidData)?,
            favorite,
        )
        .await
    }
    async fn favorite(
        &self,
        kind: &'static str,
        id: String,
        payload: Vec<u8>,
        favorite: bool,
    ) -> Result<(), ExpressionError> {
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move {
                let result =
                    persistence::favorite(session.clone(), kind, id, payload, favorite).await;
                if result.is_ok() {
                    session
                        .inner
                        .expression_changes
                        .send_modify(|revision| *revision = revision.saturating_add(1));
                }
                Ok(result)
            })
            .await?
    }
}

pub(crate) use persistence::confirmed;
