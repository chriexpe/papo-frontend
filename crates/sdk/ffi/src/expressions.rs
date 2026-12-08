//! Shared durable expressions and provider catalog metadata; media bytes use account media handles.
use crate::{
    error::FfiError, identity::parse_uuid, media_source::FfiMediaSource, session::FfiSession,
    subscription::PullStream,
};
use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;
use std::sync::Arc;
/// Exact provider metadata, validated by the SDK on favorite or outgoing admission.
#[derive(Clone, uniffi::Record)]
pub struct FfiGif {
    /// Stable provider GIF identity.
    pub id: String,
    /// Original HTTPS GIF URL.
    pub url: String,
    /// Provider attribution page.
    pub page_url: String,
    /// Provider display title, never treated as an identity.
    pub title: String,
    /// Original pixel width, or zero when the provider omitted it.
    pub width: u32,
    /// Original pixel height, or zero when the provider omitted it.
    pub height: u32,
    /// Smaller grid rendition URL; empty means use the original.
    pub preview_url: String,
    /// Preview pixel width, or zero when unknown.
    pub preview_width: u32,
    /// Preview pixel height, or zero when unknown.
    pub preview_height: u32,
}
impl From<&sdk::Gif> for FfiGif {
    fn from(value: &sdk::Gif) -> Self {
        Self {
            id: value.id.clone(),
            url: value.url.clone(),
            page_url: value.page_url.clone(),
            title: value.title.clone(),
            width: value.width,
            height: value.height,
            preview_url: value.preview_url.clone(),
            preview_width: value.preview_width,
            preview_height: value.preview_height,
        }
    }
}
impl From<FfiGif> for sdk::Gif {
    fn from(value: FfiGif) -> Self {
        Self {
            id: value.id,
            url: value.url,
            page_url: value.page_url,
            title: value.title,
            width: value.width,
            height: value.height,
            preview_url: value.preview_url,
            preview_width: value.preview_width,
            preview_height: value.preview_height,
        }
    }
}

/// Typed expression storage, lifecycle or provider failure.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiExpressionError {
    #[error("expression catalog unavailable")]
    Unavailable,
    #[error("invalid expression metadata")]
    InvalidData,
    #[error("expression catalog rate limited")]
    RateLimited,
    #[error("expression operation failed")]
    Failure { reason: FfiError },
}
impl From<sdk::ExpressionError> for FfiExpressionError {
    fn from(value: sdk::ExpressionError) -> Self {
        match value {
            sdk::ExpressionError::Unavailable => Self::Unavailable,
            sdk::ExpressionError::InvalidData => Self::InvalidData,
            sdk::ExpressionError::RateLimited => Self::RateLimited,
            sdk::ExpressionError::Storage(reason) => Self::Failure {
                reason: reason.into(),
            },
            sdk::ExpressionError::Session(reason) => Self::Failure {
                reason: reason.into(),
            },
            _ => Self::Failure {
                reason: FfiError::Unsupported,
            },
        }
    }
}
impl From<FfiError> for FfiExpressionError {
    fn from(reason: FfiError) -> Self {
        Self::Failure { reason }
    }
}
/// Original provider GIF or backend sticker identity.
#[derive(Clone, uniffi::Enum)]
pub enum FfiExpressionId {
    Gif { id: String },
    Sticker { id: String },
}
/// Shared favorite or recent expression with its original send metadata.
#[derive(Clone, uniffi::Record)]
pub struct FfiExpressionItem {
    /// Concrete provider GIF or server sticker identity.
    pub id: FfiExpressionId,
    /// Shared lightweight display label.
    pub name: String,
    /// Account-mediated preview source, when available.
    pub media: Option<FfiMediaSource>,
    /// Complete original GIF metadata, retained for an eventual send.
    pub gif: Option<FfiGif>,
}
impl From<&ui::ExpressionItem> for FfiExpressionItem {
    fn from(value: &ui::ExpressionItem) -> Self {
        Self {
            id: match &value.id {
                ui::ExpressionId::Gif(id) => FfiExpressionId::Gif { id: id.clone() },
                ui::ExpressionId::Sticker(id) => FfiExpressionId::Sticker { id: id.to_string() },
            },
            name: value.name.clone(),
            media: value.media.as_ref().map(Into::into),
            gif: value.gif.as_ref().map(Into::into),
        }
    }
}
/// Confirmed account emoji usage; selection alone never increments it.
#[derive(Clone, uniffi::Record)]
pub struct FfiEmojiUsage {
    /// Unicode glyph or canonical custom emoji UUID.
    pub emoji: String,
    /// SDK committed usage count.
    pub count: u64,
}
/// One shared durable favorite/recent/usage image.
#[derive(Clone, uniffi::Record)]
pub struct FfiExpressionLibrary {
    /// Favorites in shared saved order.
    pub favorites: Vec<FfiExpressionItem>,
    /// Confirmed sent recents in shared order.
    pub recents: Vec<FfiExpressionItem>,
    /// Confirmed usage used by shared picker and quick-reaction ranking.
    pub emoji_usage: Vec<FfiEmojiUsage>,
}
/// Typed failure of a rebuildable expression publication.
#[derive(Clone, uniffi::Enum)]
pub enum FfiExpressionFault {
    Storage,
    InvalidData,
    Superseded,
    Unsupported,
}
/// Shared complete library replacement, typed fault or terminal closure.
#[derive(Clone, uniffi::Enum)]
pub enum FfiExpressionUpdate {
    Reset { value: FfiExpressionLibrary },
    Fault { reason: FfiExpressionFault },
    Closed,
}
impl From<ui::ExpressionLibraryUpdate> for FfiExpressionUpdate {
    fn from(value: ui::ExpressionLibraryUpdate) -> Self {
        match value {
            ui::ExpressionLibraryUpdate::Reset(value) => Self::Reset {
                value: FfiExpressionLibrary {
                    favorites: value.favorites.iter().map(Into::into).collect(),
                    recents: value.recents.iter().map(Into::into).collect(),
                    emoji_usage: value
                        .emoji_usage
                        .iter()
                        .map(|(emoji, count)| FfiEmojiUsage {
                            emoji: emoji.clone(),
                            count: *count,
                        })
                        .collect(),
                },
            },
            ui::ExpressionLibraryUpdate::Fault(reason) => Self::Fault {
                reason: match reason {
                    sdk::ExpressionFault::Storage => FfiExpressionFault::Storage,
                    sdk::ExpressionFault::InvalidData => FfiExpressionFault::InvalidData,
                    sdk::ExpressionFault::Superseded => FfiExpressionFault::Superseded,
                    _ => FfiExpressionFault::Unsupported,
                },
            },
            ui::ExpressionLibraryUpdate::Closed => Self::Closed,
        }
    }
}
/// Pull observation of the account's durable shared expression library.
#[derive(uniffi::Object)]
pub struct FfiExpressionSubscription {
    initial: FfiExpressionUpdate,
    stream: PullStream<ui::ExpressionLibraryUpdate>,
}
#[uniffi::export]
impl FfiExpressionSubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiExpressionUpdate {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    pub async fn next(&self) -> Result<Option<FfiExpressionUpdate>, FfiError> {
        Ok(self.stream.next().await?.map(Into::into))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
/// One account-bound provider catalog response.
#[derive(Clone, uniffi::Record)]
pub struct FfiCatalogPage {
    /// Connection epoch of this request.
    pub generation: u64,
    /// Original provider GIF metadata in response order.
    pub gifs: Vec<FfiGif>,
    /// Exact next provider offset, when another page exists.
    pub next_offset: Option<u32>,
}
impl From<sdk::Generated<sdk::CatalogPage>> for FfiCatalogPage {
    fn from(value: sdk::Generated<sdk::CatalogPage>) -> Self {
        Self {
            generation: value.generation.get(),
            gifs: value.value.gifs.iter().map(Into::into).collect(),
            next_offset: value.value.next_offset,
        }
    }
}
/// One provider response of trending search terms.
#[derive(Clone, uniffi::Record)]
pub struct FfiTrendingSearches {
    /// Connection epoch of the request.
    pub generation: u64,
    /// Trending terms in provider order.
    pub searches: Vec<String>,
}
#[uniffi::export]
impl FfiSession {
    /// Observes confirmed shared favorites, recents and emoji usage.
    pub async fn observe_expressions(
        &self,
    ) -> Result<Arc<FfiExpressionSubscription>, FfiExpressionError> {
        let value = ui::ExpressionLibraryService::new(self.inner.clone())
            .subscribe()
            .await?;
        let initial = value.baseline.clone().into();
        let stream = futures_util::stream::unfold(Some(value), |value| async move {
            let mut value = value?;
            let next = value.next().await;
            let closed = matches!(next, ui::ExpressionLibraryUpdate::Closed);
            Some((next, if closed { None } else { Some(value) }))
        });
        Ok(Arc::new(FfiExpressionSubscription {
            initial,
            stream: PullStream::new(stream),
        }))
    }
    /// Adds or removes validated original GIF metadata from this account's durable favorites.
    pub async fn favorite_gif(
        &self,
        gif: FfiGif,
        favorite: bool,
    ) -> Result<(), FfiExpressionError> {
        self.inner
            .expressions()
            .favorite_gif(gif.into(), favorite)
            .await
            .map_err(Into::into)
    }
    /// Adds or removes a concrete server sticker favorite through shared persistence.
    pub async fn favorite_sticker(
        &self,
        emoji_id: String,
        name: String,
        favorite: bool,
    ) -> Result<(), FfiExpressionError> {
        self.inner
            .expressions()
            .favorite_sticker(
                sdk::Sticker {
                    id: parse_uuid(&emoji_id)?,
                    name,
                },
                favorite,
            )
            .await
            .map_err(Into::into)
    }
    /// Requests one provider trending page through the account's shared catalog service.
    pub async fn trending_gifs(&self, offset: u32) -> Result<FfiCatalogPage, FfiExpressionError> {
        self.inner
            .expressions()
            .trending(offset)
            .await
            .map(Into::into)
            .map_err(Into::into)
    }
    /// Requests one provider search page through the account's shared catalog service.
    pub async fn search_gifs(
        &self,
        query: String,
        offset: u32,
    ) -> Result<FfiCatalogPage, FfiExpressionError> {
        self.inner
            .expressions()
            .search(query, offset)
            .await
            .map(Into::into)
            .map_err(Into::into)
    }
    /// Reads the provider's current trending terms through the shared catalog service.
    pub async fn trending_gif_searches(&self) -> Result<FfiTrendingSearches, FfiExpressionError> {
        self.inner
            .expressions()
            .trending_searches()
            .await
            .map(|value| FfiTrendingSearches {
                generation: value.generation.get(),
                searches: value.value,
            })
            .map_err(Into::into)
    }
}
