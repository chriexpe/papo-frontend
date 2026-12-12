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

/// A picked GIF as the message that sends it: its link, which the server makes a GIF embed, and
/// the GIF's metadata for confirmed-send bookkeeping. Selection records no recent.
///
/// # Errors
/// Returns `InvalidData` when the GIF's metadata fails the shared validation.
#[uniffi::export]
pub fn gif_message(
    gif: FfiGif,
) -> Result<crate::outgoing_payload::FfiOutgoingMessage, FfiExpressionError> {
    let message = sdk::Gif::from(gif).message()?;
    Ok((&message).into())
}

/// Typed expression storage, lifecycle or provider failure.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiExpressionError {
    /// The configured provider catalog is unavailable to this account.
    #[error("expression catalog unavailable")]
    Unavailable,
    /// Stored or supplied expression metadata failed shared validation.
    #[error("invalid expression metadata")]
    InvalidData,
    /// The provider rejected the request under its rate limit.
    #[error("expression catalog rate limited")]
    RateLimited,
    /// Account lifecycle, storage or an unsupported shared failure.
    #[error("expression operation failed")]
    Failure {
        /// Sanitized underlying failure category.
        reason: FfiError,
    },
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
    /// A provider GIF retained in shared favorites or recents.
    Gif {
        /// Stable provider identity, independent of the display title.
        id: String,
    },
    /// A locally owned GIF, interpreted only through the exact account's SDK service.
    OwnedGif {
        /// SDK expression identity, never a local digest.
        id: String,
    },
    /// A server custom emoji used as a sticker.
    Sticker {
        /// Exact backend emoji UUID.
        id: String,
    },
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
    /// Original owned-GIF identity for ordinary attachment selection.
    pub owned_gif: Option<crate::owned_gif::FfiOwnedGif>,
}
impl From<&ui::ExpressionItem> for FfiExpressionItem {
    fn from(value: &ui::ExpressionItem) -> Self {
        Self {
            id: match &value.id {
                ui::ExpressionId::Gif(id) => FfiExpressionId::Gif { id: id.clone() },
                ui::ExpressionId::OwnedGif(id) => FfiExpressionId::OwnedGif { id: id.to_string() },
                ui::ExpressionId::Sticker(id) => FfiExpressionId::Sticker { id: id.to_string() },
            },
            name: value.name.clone(),
            media: value.media.as_ref().map(Into::into),
            gif: value.gif.as_ref().map(Into::into),
            owned_gif: value.owned_gif.as_ref().map(Into::into),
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
    /// The account's expression storage could not be read.
    Storage,
    /// Persisted metadata failed shared validation.
    InvalidData,
    /// A newer account generation superseded the publication.
    Superseded,
    /// A future shared failure category unknown to this binding.
    Unsupported,
}
/// Shared complete library replacement, typed fault or terminal closure.
#[derive(Clone, uniffi::Enum)]
pub enum FfiExpressionUpdate {
    /// Replace the complete previously applied expression image.
    Reset {
        /// Coherent favorites, recents and usage from one shared publication.
        value: FfiExpressionLibrary,
    },
    /// The latest rebuild failed; this does not imply an empty library.
    Fault {
        /// Typed reason the new image could not be produced.
        reason: FfiExpressionFault,
    },
    /// The captured account incarnation ended.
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
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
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
    ///
    /// # Errors
    /// Returns the shared storage or account-lifecycle failure if subscription fails.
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
    ///
    /// # Errors
    /// Returns invalid-data errors for rejected GIF metadata or the shared persistence
    /// and account-lifecycle failure when the favorite change cannot be committed.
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
    ///
    /// # Errors
    /// Returns invalid-input errors for a malformed emoji UUID, invalid-data errors
    /// for rejected metadata, or the shared persistence/account-lifecycle failure.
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
    ///
    /// # Errors
    /// Returns the shared provider-availability, rate-limit, metadata or session failure.
    pub async fn trending_gifs(&self, offset: u32) -> Result<FfiCatalogPage, FfiExpressionError> {
        self.inner
            .expressions()
            .trending(offset)
            .await
            .map(Into::into)
            .map_err(Into::into)
    }
    /// Requests one provider search page through the account's shared catalog service.
    ///
    /// # Errors
    /// Returns the shared query-validation, provider, rate-limit or session failure.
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
    ///
    /// # Errors
    /// Returns the shared provider-availability, rate-limit, metadata or session failure.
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

#[cfg(test)]
mod tests {
    use super::{FfiExpressionError, FfiGif, gif_message};

    fn gif(url: &str) -> FfiGif {
        FfiGif {
            id: "abc".into(),
            url: url.into(),
            page_url: "https://giphy.com/gifs/abc".into(),
            title: "A GIF".into(),
            width: 200,
            height: 100,
            preview_url: String::new(),
            preview_width: 0,
            preview_height: 0,
        }
    }

    #[test]
    fn a_picked_gif_sends_its_link_with_its_metadata() {
        let message = gif_message(gif("https://giphy.com/gifs/abc")).unwrap();
        assert_eq!(message.content, "https://giphy.com/gifs/abc");
        assert_eq!(message.gif.map(|gif| gif.id).as_deref(), Some("abc"));
        assert!(message.attachments.is_empty());
    }

    #[test]
    fn a_gif_with_an_unsafe_link_is_refused() {
        assert!(matches!(
            gif_message(gif("http://giphy.com/gifs/abc")),
            Err(FfiExpressionError::InvalidData)
        ));
    }
}
