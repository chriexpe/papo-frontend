//! Shared catalog, shortcode resolution, Unicode lookup and picker ranking; never image bytes.

use std::sync::Arc;

use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;

use crate::{
    content::FfiContent, error::FfiError, expressions::FfiEmojiUsage, media_source::FfiMediaSource,
    reaction_records::FfiReactionEmoji, session::FfiSession, subscription::Watch,
};

/// One server emoji's lightweight identity and account-scoped media description.
#[derive(Clone, uniffi::Record)]
pub struct FfiCustomEmoji {
    /// Stable backend emoji UUID.
    pub id: String,
    /// Confirmed shortcode name.
    pub name: String,
    /// Original backend image format.
    pub format: String,
    /// Exact backend creation time.
    pub created_at: String,
    /// The shared media service resolves this source through its owning account.
    pub source: FfiMediaSource,
}

impl From<&sdk::CustomEmoji> for FfiCustomEmoji {
    fn from(value: &sdk::CustomEmoji) -> Self {
        Self {
            id: value.id.to_string(),
            name: value.name.clone(),
            format: value.format.clone(),
            created_at: value.created_at.clone(),
            source: value.source().into(),
        }
    }
}

/// Exact immutable catalog; one shared shortcode index is retained for this revision.
#[derive(uniffi::Object)]
pub struct FfiEmojiCatalog {
    pub(crate) inner: Arc<sdk::EmojiCatalog>,
    pub(crate) account: sdk::AccountId,
    pub(crate) resolved: ui::message_content::CustomEmojis,
}

impl FfiEmojiCatalog {
    fn new(inner: Arc<sdk::EmojiCatalog>, account: sdk::AccountId) -> Arc<Self> {
        let resolved = ui::message_content::CustomEmojis::new(&inner);
        Arc::new(Self {
            inner,
            account,
            resolved,
        })
    }
}

/// A coherent catalog publication, suitable for a native picker without fetching images.
#[derive(Clone, uniffi::Record)]
pub struct FfiEmojiCatalogView {
    /// Account whose server supplied the catalog.
    pub account: crate::identity::FfiAccountId,
    /// SDK catalog revision.
    pub revision: u64,
    /// Lightweight entries in backend order.
    pub emojis: Vec<FfiCustomEmoji>,
}

/// Categories from the SDK's shared Unicode emoji table.
#[derive(Clone, uniffi::Enum)]
pub enum FfiEmojiCategory {
    /// Faces, people and gestures.
    SmileysAndPeople,
    /// Animals, plants and nature.
    AnimalsAndNature,
    /// Food and drink.
    FoodAndDrink,
    /// Sports, games and other activities.
    Activities,
    /// Travel, buildings and places.
    TravelAndPlaces,
    /// Objects and tools.
    Objects,
    /// Symbols and signs.
    Symbols,
    /// Flags.
    Flags,
}

impl From<ui::EmojiCategory> for FfiEmojiCategory {
    fn from(value: ui::EmojiCategory) -> Self {
        match value {
            ui::EmojiCategory::SmileysAndPeople => Self::SmileysAndPeople,
            ui::EmojiCategory::AnimalsAndNature => Self::AnimalsAndNature,
            ui::EmojiCategory::FoodAndDrink => Self::FoodAndDrink,
            ui::EmojiCategory::Activities => Self::Activities,
            ui::EmojiCategory::TravelAndPlaces => Self::TravelAndPlaces,
            ui::EmojiCategory::Objects => Self::Objects,
            ui::EmojiCategory::Symbols => Self::Symbols,
            ui::EmojiCategory::Flags => Self::Flags,
        }
    }
}

/// One entry from the shared Unicode table; native rendering chooses the glyph font.
#[derive(Clone, uniffi::Record)]
pub struct FfiUnicodeEmoji {
    /// Complete glyph sequence, including any required variation selectors.
    pub glyph: String,
    /// Shared picker category.
    pub category: FfiEmojiCategory,
    /// Canonical shortcode.
    pub code: String,
    /// English searchable name.
    pub name_en: String,
    /// Portuguese searchable name.
    pub name_pt: String,
}

impl From<&ui::UnicodeEmoji> for FfiUnicodeEmoji {
    fn from(value: &ui::UnicodeEmoji) -> Self {
        Self {
            glyph: value.glyph.to_owned(),
            category: value.category.into(),
            code: value.code.to_owned(),
            name_en: value.name(ui::EmojiLanguage::English).to_owned(),
            name_pt: value.name(ui::EmojiLanguage::Portuguese).to_owned(),
        }
    }
}

/// A ranked shared suggestion with its concrete rendering identity.
#[derive(Clone, uniffi::Enum)]
pub enum FfiEmojiSuggestion {
    /// A server emoji; resolve its source through the same account's media service.
    Custom {
        /// Exact catalog metadata and account-scoped media source.
        emoji: FfiCustomEmoji,
    },
    /// A Unicode glyph from the SDK table.
    Unicode {
        /// Complete shared Unicode table entry.
        emoji: FfiUnicodeEmoji,
    },
}

impl From<ui::EmojiSuggestion> for FfiEmojiSuggestion {
    fn from(value: ui::EmojiSuggestion) -> Self {
        match value {
            ui::EmojiSuggestion::Custom(value) => Self::Custom {
                emoji: (&value).into(),
            },
            ui::EmojiSuggestion::Unicode(value) => Self::Unicode {
                emoji: value.into(),
            },
        }
    }
}

#[uniffi::export]
impl FfiEmojiCatalog {
    /// Returns lightweight metadata once per accepted catalog revision.
    pub fn snapshot(&self) -> FfiEmojiCatalogView {
        FfiEmojiCatalogView {
            account: self.account.into(),
            revision: self.inner.revision,
            emojis: self.inner.emojis.iter().map(Into::into).collect(),
        }
    }

    /// Resolves message shortcodes against this revision's already-built shared index.
    #[must_use]
    pub fn parse(&self, source: &str) -> Arc<FfiContent> {
        FfiContent::from_arc(Arc::new(self.resolved.parse(source)))
    }

    /// Applies shared custom/Unicode ranking, preserving its ordering and result limit.
    pub fn search(&self, query: &str, limit: u32) -> Vec<FfiEmojiSuggestion> {
        ui::emoji_search(query, &self.inner.emojis, limit as usize)
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// Resolves confirmed account usage against this catalog; absent custom emojis are omitted.
    pub fn frequent(&self, usage: Vec<FfiEmojiUsage>, count: u32) -> Vec<FfiReactionEmoji> {
        let usage: Vec<_> = usage
            .into_iter()
            .map(|value| (value.emoji, value.count))
            .collect();
        let count = (count as usize).min(usage.len());
        ui::frequent_emoji(&usage, Some(&self.inner), count)
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// Applies the SDK's usage/default quick-reaction policy with no native ranking copy.
    pub fn quick_reactions(&self, usage: Vec<FfiEmojiUsage>, count: u32) -> Vec<FfiReactionEmoji> {
        let usage: Vec<_> = usage
            .into_iter()
            .map(|value| (value.emoji, value.count))
            .collect();
        let count = (count as usize).min(
            usage
                .len()
                .saturating_add(ui::DEFAULT_QUICK_REACTIONS.len()),
        );
        ui::quick_reactions(&usage, Some(&self.inner), count)
            .into_iter()
            .map(Into::into)
            .collect()
    }
}

/// Returns the shared Unicode picker table in its canonical order.
#[uniffi::export]
pub fn unicode_emojis() -> Vec<FfiUnicodeEmoji> {
    ui::unicode_emoji().iter().map(Into::into).collect()
}

/// Resolves one complete glyph sequence through the shared table.
#[uniffi::export]
pub fn unicode_emoji(glyph: &str) -> Option<FfiUnicodeEmoji> {
    ui::unicode_emoji_of(glyph).map(Into::into)
}

/// Searches the shared Unicode table without requiring an account catalog.
#[uniffi::export]
pub fn search_unicode_emoji(query: &str, limit: u32) -> Vec<FfiEmojiSuggestion> {
    ui::emoji_search(query, &[], limit as usize)
        .into_iter()
        .map(Into::into)
        .collect()
}

/// Catalog evidence; a fault does not turn a previously known catalog into an empty one.
#[derive(Clone, uniffi::Enum)]
pub enum FfiEmojiCatalogUpdate {
    /// An accepted immutable catalog and parser revision.
    Ready {
        /// Original immutable catalog and its already-built shortcode index.
        catalog: Arc<FfiEmojiCatalog>,
    },
    /// The rebuildable catalog could not be read or refreshed.
    Fault,
    /// The original account capability ended.
    Closed,
}

/// Pull observation over the SDK's existing coalescing catalog watch.
#[derive(uniffi::Object)]
pub struct FfiEmojiCatalogSubscription {
    updates: Watch<sdk::EmojiCatalogUpdate>,
    account: sdk::AccountId,
}

#[uniffi::export]
impl FfiEmojiCatalogSubscription {
    /// Returns the initial state once, then accepted changes. Closed is followed by end of stream.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiEmojiCatalogUpdate>, FfiError> {
        Ok(self.updates.next().await?.map(|value| match value {
            sdk::EmojiCatalogUpdate::Ready(inner) => FfiEmojiCatalogUpdate::Ready {
                catalog: FfiEmojiCatalog::new(inner, self.account),
            },
            sdk::EmojiCatalogUpdate::Fault => FfiEmojiCatalogUpdate::Fault,
            _ => {
                self.updates.close();
                FfiEmojiCatalogUpdate::Closed
            }
        }))
    }

    /// Wakes a pending pull and releases this observer's SDK receiver.
    pub fn cancel(&self) {
        self.updates.close();
    }
}

/// Typed failure for explicit catalog refresh; diagnostics never carry raw server bodies.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiEmojiCatalogError {
    /// The shared catalog media could not be retrieved.
    #[error("emoji media unavailable")]
    Media {
        /// Typed failure from the account's shared media capability.
        reason: crate::media_error::FfiMediaError,
    },
    /// The backend exceeded the SDK catalog limit.
    #[error("emoji catalog too large")]
    TooMany,
    /// Lifecycle or storage failure.
    #[error("emoji catalog failed")]
    Failure {
        /// Sanitized lifecycle, storage or unsupported-failure category.
        reason: FfiError,
    },
}

impl From<sdk::EmojiCatalogError> for FfiEmojiCatalogError {
    fn from(value: sdk::EmojiCatalogError) -> Self {
        match value {
            sdk::EmojiCatalogError::Media(reason) => Self::Media {
                reason: reason.into(),
            },
            sdk::EmojiCatalogError::TooMany => Self::TooMany,
            sdk::EmojiCatalogError::Storage(reason) => Self::Failure {
                reason: reason.into(),
            },
            sdk::EmojiCatalogError::Session(reason) => Self::Failure {
                reason: reason.into(),
            },
            _ => Self::Failure {
                reason: FfiError::Unsupported,
            },
        }
    }
}

#[uniffi::export]
impl FfiSession {
    /// Observes this exact account's custom emoji catalog and retained initialization state.
    ///
    /// # Errors
    /// Returns the SDK lifecycle or storage failure if this account cannot open its catalog.
    pub async fn observe_emoji_catalog(
        &self,
    ) -> Result<Arc<FfiEmojiCatalogSubscription>, FfiError> {
        Ok(Arc::new(FfiEmojiCatalogSubscription {
            updates: Watch::new(self.inner.emoji_catalog().subscribe().await?),
            account: self.inner.account(),
        }))
    }

    /// Requests one shared refresh without creating another cache or media request policy.
    ///
    /// # Errors
    /// Returns the shared media, catalog-size, storage or session failure when refresh fails.
    pub async fn refresh_emoji_catalog(&self) -> Result<(), FfiEmojiCatalogError> {
        self.inner
            .emoji_catalog()
            .refresh()
            .await
            .map_err(Into::into)
    }
}
