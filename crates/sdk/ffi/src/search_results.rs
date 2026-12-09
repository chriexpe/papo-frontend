//! Immutable backend pages and SDK-owned accumulated result projection; no reconstructed hit authority.
use crate::{
    content::FfiContent, history_records::FfiChronologicalPoint, identity::FfiAccountId,
    message::FfiMessage, search::FfiSearchError,
};
use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;
use std::sync::{Arc, Mutex};

/// Exact cursor captured from an accepted query page. Foreign code cannot manufacture or retarget it.
#[derive(uniffi::Object)]
pub struct FfiSearchCursor {
    pub(crate) inner: sdk::SearchCursor,
    pub(crate) surface: Arc<()>,
    pub(crate) query: Arc<()>,
    pub(crate) window: ui::SearchWindow,
}
/// Original accepted SDK page bound to one surface and query.
#[derive(uniffi::Object)]
pub struct FfiSearchPage {
    pub(crate) inner: sdk::SearchPage,
    pub(crate) surface: Arc<()>,
    pub(crate) query: Arc<()>,
    pub(crate) window: ui::SearchWindow,
    pub(crate) from_cursor: Option<sdk::SearchCursor>,
}
/// Immutable original shared result row and its source hit.
#[derive(uniffi::Object)]
pub struct FfiSearchHit {
    pub(crate) inner: Arc<ui::SearchResultItem>,
    pub(crate) surface: Arc<()>,
}
/// Detached shared search row preserving sparse backend metadata.
#[derive(Clone, uniffi::Record)]
pub struct FfiSearchHitView {
    /// Immutable original payload; absent fields remain absent.
    pub message: Arc<FfiMessage>,
    /// Shared parsed content for this row.
    pub content: Arc<FfiContent>,
    /// Exact source channel UUID.
    pub channel_id: String,
    /// Backend channel label, when supplied.
    pub channel_name: Option<String>,
    /// Backend author username, when supplied.
    pub author_username: Option<String>,
    /// Exact timestamp and UUID ordering tuple.
    pub key: FfiChronologicalPoint,
}
#[uniffi::export]
impl FfiSearchHit {
    /// Returns one coherent image of this shared projection.
    #[must_use]
    pub fn snapshot(&self) -> FfiSearchHitView {
        FfiSearchHitView {
            message: Arc::new((&self.inner.message).into()),
            content: FfiContent::from_arc(Arc::clone(&self.inner.content)),
            channel_id: self.inner.channel.to_string(),
            channel_name: self.inner.channel_name.clone(),
            author_username: self.inner.author_username.clone(),
            key: self.inner.key.into(),
        }
    }
}
/// Shared exact or lower-bound count after local filtering.
#[derive(Clone, uniffi::Enum)]
pub enum FfiSearchCount {
    /// Complete known count after applying the shared local calendar filter.
    Exact {
        /// Number of accepted results.
        count: u64,
    },
    /// More backend pages may contribute accepted results.
    AtLeast {
        /// Proven lower bound of accepted results.
        count: u64,
    },
}
/// One accepted shared result publication with opaque next-page capability.
#[derive(Clone, uniffi::Record)]
pub struct FfiSearchBatch {
    /// Exact originating account.
    pub account: FfiAccountId,
    /// Connection epoch of the accepted query.
    pub generation: u64,
    /// Rows supplied by this publication: all for snapshot, new rows for append.
    pub items: Vec<Arc<FfiSearchHit>>,
    /// Exact or lower-bound count after local-day filtering.
    pub count: FfiSearchCount,
    /// Original cursor bound to this surface and accepted query.
    pub next: Option<Arc<FfiSearchCursor>>,
    /// Shared indication to continue paging for an incomplete filtered page.
    pub wants_next: bool,
}
/// One accumulated query's shared `SearchResults`. Its append method delivers only newly admitted rows.
#[derive(uniffi::Object)]
pub struct FfiSearchResults {
    inner: Mutex<ui::SearchResults>,
    account: sdk::AccountId,
    generation: sdk::Generation,
    surface: Arc<()>,
    query: Arc<()>,
    window: ui::SearchWindow,
}
impl FfiSearchResults {
    fn batch(&self, inner: &ui::SearchResults, start: usize) -> FfiSearchBatch {
        FfiSearchBatch {
            account: self.account.into(),
            generation: self.generation.get(),
            items: inner.items()[start..]
                .iter()
                .map(|item| {
                    Arc::new(FfiSearchHit {
                        inner: Arc::clone(item),
                        surface: Arc::clone(&self.surface),
                    })
                })
                .collect(),
            count: match inner.count() {
                ui::SearchCount::Exact(count) => FfiSearchCount::Exact {
                    count: count as u64,
                },
                ui::SearchCount::AtLeast(count) => FfiSearchCount::AtLeast {
                    count: count as u64,
                },
            },
            next: inner.next().map(|cursor| {
                Arc::new(FfiSearchCursor {
                    inner: cursor.clone(),
                    surface: Arc::clone(&self.surface),
                    query: Arc::clone(&self.query),
                    window: self.window,
                })
            }),
            wants_next: inner.wants_next(),
        }
    }
}
#[uniffi::export]
impl FfiSearchPage {
    /// Creates the canonical result accumulator from this query's first page.
    ///
    /// # Errors
    /// Returns `FfiSearchError::InvalidData` if this page is a continuation rather than a first page.
    pub fn results(&self) -> Result<Arc<FfiSearchResults>, FfiSearchError> {
        if self.from_cursor.is_some() {
            return Err(FfiSearchError::InvalidData);
        }
        Ok(Arc::new(FfiSearchResults {
            inner: Mutex::new(ui::SearchResults::first_within(&self.inner, self.window)),
            account: self.inner.account,
            generation: self.inner.generation,
            surface: Arc::clone(&self.surface),
            query: Arc::clone(&self.query),
            window: self.window,
        }))
    }
}
#[uniffi::export]
impl FfiSearchResults {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiSearchBatch {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.batch(&inner, 0)
    }
    /// Rejects cross-query, cross-incarnation and out-of-order pages before changing the projection.
    ///
    /// # Errors
    /// Returns `FfiSearchError::InvalidData` for a different surface, query, account,
    /// generation or predecessor cursor, including repeated or terminal-page appends.
    pub fn append(&self, page: &Arc<FfiSearchPage>) -> Result<FfiSearchBatch, FfiSearchError> {
        // Foreign object identity stays here; the continuation, account and generation
        // checks are the shared results' own.
        if !Arc::ptr_eq(&self.surface, &page.surface) || !Arc::ptr_eq(&self.query, &page.query) {
            return Err(FfiSearchError::InvalidData);
        }
        let from = page
            .from_cursor
            .as_ref()
            .ok_or(FfiSearchError::InvalidData)?;
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let start = inner.items().len();
        inner
            .append_after(from, &page.inner)
            .map_err(|_| FfiSearchError::InvalidData)?;
        Ok(self.batch(&inner, start))
    }
    /// Reprojects parsed emoji after a catalog revision; returned rows replace the current list.
    ///
    /// # Errors
    /// Returns `FfiSearchError::InvalidData` if the catalog belongs to another account.
    pub fn set_custom_emojis(
        &self,
        catalog: &Arc<crate::emoji::FfiEmojiCatalog>,
    ) -> Result<FfiSearchBatch, FfiSearchError> {
        if self.account != catalog.account {
            return Err(FfiSearchError::InvalidData);
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.set_custom_emojis(&catalog.resolved);
        Ok(self.batch(&inner, 0))
    }
}
