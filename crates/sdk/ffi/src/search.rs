//! Revocable search surfaces. Requests, grammar, query cancellation and result identity stay in SDK.
use crate::{
    error::FfiError,
    identity::FfiAccountId,
    observation::Observations,
    search_draft::{FfiSearchCalendar, FfiSearchDraft, FfiSearchScope},
    search_results::{FfiSearchCursor, FfiSearchHit, FfiSearchPage},
    session::FfiSession,
    subscription::PullStream,
    timeline_config::FfiTimeZone,
};
use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;
use std::{
    future::{Future, poll_fn},
    sync::{Arc, Mutex},
    task::Poll,
};

/// Typed request or boundary rejection, with no raw query in diagnostic text.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiSearchError {
    /// Query, page, calendar or source identity failed shared/boundary validation.
    #[error("invalid search input")]
    InvalidData,
    /// The query was explicitly canceled or replaced by another query.
    #[error("search canceled")]
    Cancelled,
    /// Account lifetime, transport or unsupported shared failure.
    #[error("search failed")]
    Failure {
        /// Sanitized underlying failure without raw search text.
        reason: FfiError,
    },
}
impl From<sdk::SearchError> for FfiSearchError {
    fn from(value: sdk::SearchError) -> Self {
        match value {
            sdk::SearchError::InvalidData => Self::InvalidData,
            sdk::SearchError::Canceled => Self::Cancelled,
            sdk::SearchError::Session(reason) => Self::Failure {
                reason: reason.into(),
            },
            _ => Self::Failure {
                reason: FfiError::Unsupported,
            },
        }
    }
}
impl From<FfiError> for FfiSearchError {
    fn from(reason: FfiError) -> Self {
        Self::Failure { reason }
    }
}
/// Shared query status; exact page authority travels on the direct result.
#[derive(Clone, uniffi::Enum)]
pub enum FfiSearchStatus {
    /// No accepted active query, or the prior query was canceled.
    Idle,
    /// The exact shared query is awaiting a page.
    Loading,
    /// A page was accepted; the request returns its original opaque result.
    Ready,
    /// The direct request carries the typed failure.
    Fault,
    /// The original account capability ended.
    Closed,
}
impl From<&ui::SearchUpdate> for FfiSearchStatus {
    fn from(value: &ui::SearchUpdate) -> Self {
        match value {
            ui::SearchUpdate::Idle => Self::Idle,
            ui::SearchUpdate::Loading => Self::Loading,
            ui::SearchUpdate::Ready(_) => Self::Ready,
            ui::SearchUpdate::Fault => Self::Fault,
            _ => Self::Closed,
        }
    }
}
/// Single-consumer observation of shared query status.
#[derive(uniffi::Object)]
pub struct FfiSearchSubscription {
    initial: FfiSearchStatus,
    stream: Arc<PullStream<ui::SearchUpdate>>,
}
#[uniffi::export]
impl FfiSearchSubscription {
    /// Returns one coherent image of this shared projection.
    #[must_use]
    pub fn snapshot(&self) -> FfiSearchStatus {
        self.initial.clone()
    }
    /// Readiness is observed; the exact page is returned by its request, retaining its opaque query identity.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiSearchStatus>, FfiError> {
        Ok(self.stream.next().await?.map(|value| (&value).into()))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
struct State {
    released: bool,
    query: Option<Arc<()>>,
    observations: Observations,
}
/// One revocable shared search surface, independent of every timeline.
#[derive(uniffi::Object)]
pub struct FfiSearch {
    inner: ui::SearchService,
    pub(crate) session: sdk::Session,
    pub(crate) identity: Arc<()>,
    state: Mutex<State>,
    release: tokio_util::sync::CancellationToken,
}
impl FfiSearch {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(crate) fn ensure_open(&self) -> Result<(), FfiError> {
        if self.lock().released || self.session.is_closed() {
            Err(FfiError::Closed)
        } else {
            Ok(())
        }
    }
}
/// Original SDK navigation target after revalidating the search hit.
#[derive(Clone, uniffi::Record)]
pub struct FfiSearchTarget {
    /// Original account containing the accepted hit.
    pub account: FfiAccountId,
    /// Source generation revalidated by the shared search service.
    pub generation: u64,
    /// Exact backend conversation UUID.
    pub channel_id: String,
    /// Exact backend message UUID.
    pub message_id: String,
    /// Original unrounded message creation timestamp for focused navigation.
    pub created_at: String,
}
#[uniffi::export]
impl FfiSearch {
    /// Parses a draft through shared search grammar using this account's current name evidence.
    ///
    /// # Errors
    /// Returns `Closed` for a released surface or account, or `InvalidInput` for
    /// malformed scope identities or calendar values. Grammar issues remain in the draft.
    pub fn read(
        &self,
        raw: String,
        scope: FfiSearchScope,
        calendar: FfiSearchCalendar,
    ) -> Result<Arc<FfiSearchDraft>, FfiError> {
        self.ensure_open()?;
        let source = self.session.subscribe_resources();
        let resources = Arc::clone(&source.borrow());
        let scope = scope.scope(self.session.account().user())?;
        let calendar = calendar.try_into()?;
        let inner = sdk::SearchDraft::read(
            &raw,
            &sdk::SearchNames {
                resources: &resources,
            },
            scope,
            calendar,
        );
        Ok(Arc::new(FfiSearchDraft {
            owner: Arc::clone(&self.identity),
            raw,
            inner,
            resources,
            scope,
            calendar,
        }))
    }
    /// Captures the current shared image together with its subsequent observation.
    ///
    /// # Errors
    /// Returns `FfiError::Closed` if this search surface was released.
    pub fn subscribe(&self) -> Result<Arc<FfiSearchSubscription>, FfiError> {
        let mut state = self.lock();
        if state.released {
            return Err(FfiError::Closed);
        }
        let value = self.inner.subscribe();
        let initial = (&value.baseline).into();
        let stream = Arc::new(PullStream::new(futures_util::stream::unfold(
            Some(value),
            |value| async move {
                let mut value = value?;
                let next = value.next().await;
                let closed = matches!(next, ui::SearchUpdate::Closed);
                Some((next, if closed { None } else { Some(value) }))
            },
        )));
        state.observations.register(&stream);
        Ok(Arc::new(FfiSearchSubscription { initial, stream }))
    }
    /// Submits this surface's exact parsed draft using shared calendar localization and cancellation.
    ///
    /// # Errors
    /// Returns `InvalidData` for a foreign or invalid draft or unrepresentable timezone
    /// interval, `Cancelled` when another query supersedes this one, and typed shared
    /// session/transport failures. Release returns a closed-account failure.
    pub async fn search(
        &self,
        draft: Arc<FfiSearchDraft>,
        time_zone: FfiTimeZone,
    ) -> Result<Arc<FfiSearchPage>, FfiSearchError> {
        if !Arc::ptr_eq(&draft.owner, &self.identity) {
            return Err(FfiSearchError::InvalidData);
        }
        let query = draft
            .inner
            .query()
            .map_err(|_| FfiSearchError::InvalidData)?
            .clone();
        let offsets = time_zone
            .into_provider()
            .map_err(|_| FfiSearchError::InvalidData)?;
        let (query, window) =
            ui::localize_search(query, offsets.as_ref()).ok_or(FfiSearchError::InvalidData)?;
        let token = Arc::new(());
        let mut request = Box::pin(self.inner.search(query));
        // SDK search admission happens synchronously in its first poll. Bind the opaque
        // foreign query identity in the same short critical section, so calls on separate
        // foreign executor threads cannot invert those two admissions. No lock crosses an await.
        let first = poll_fn(|cx| {
            let mut state = self.lock();
            if state.released {
                return Poll::Ready(Err(FfiSearchError::from(FfiError::Closed)));
            }
            state.query = Some(Arc::clone(&token));
            Poll::Ready(Ok(request.as_mut().poll(cx)))
        })
        .await?;
        let result = match first {
            Poll::Ready(result) => result?,
            Poll::Pending => tokio::select! { biased;
                () = self.release.cancelled() => return Err(FfiError::Closed.into()),
                result = request => result?,
            },
        };
        let state = self.lock();
        if state.released
            || !state
                .query
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, &token))
        {
            return Err(FfiSearchError::Cancelled);
        }
        Ok(Arc::new(FfiSearchPage {
            inner: result,
            surface: Arc::clone(&self.identity),
            query: token,
            window,
            from_cursor: None,
        }))
    }
    /// Loads the original opaque cursor for this surface's active query.
    ///
    /// # Errors
    /// Returns `Cancelled` for a cursor outside the active query, a closed failure
    /// after release, or the shared page-validation/session/transport failure.
    pub async fn page(
        &self,
        cursor: Arc<FfiSearchCursor>,
    ) -> Result<Arc<FfiSearchPage>, FfiSearchError> {
        let mut request = Box::pin(self.inner.page(cursor.inner.clone()));
        let first = poll_fn(|cx| {
            let state = self.lock();
            if state.released {
                return Poll::Ready(Err(FfiSearchError::from(FfiError::Closed)));
            }
            if !Arc::ptr_eq(&self.identity, &cursor.surface)
                || !state
                    .query
                    .as_ref()
                    .is_some_and(|active| Arc::ptr_eq(active, &cursor.query))
            {
                return Poll::Ready(Err(FfiSearchError::Cancelled));
            }
            Poll::Ready(Ok(request.as_mut().poll(cx)))
        })
        .await?;
        let result = match first {
            Poll::Ready(result) => result?,
            Poll::Pending => tokio::select! { biased;
                () = self.release.cancelled() => return Err(FfiError::Closed.into()),
                result = request => result?,
            },
        };
        let state = self.lock();
        if state.released
            || !state
                .query
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, &cursor.query))
        {
            return Err(FfiSearchError::Cancelled);
        }
        Ok(Arc::new(FfiSearchPage {
            inner: result,
            surface: Arc::clone(&self.identity),
            query: Arc::clone(&cursor.query),
            window: cursor.window,
            from_cursor: Some(cursor.inner.clone()),
        }))
    }
    /// Revalidates the exact SDK hit before navigation; no timeline or read state is changed.
    ///
    /// # Errors
    /// Returns `InvalidData` for a hit from another search surface, a closed failure
    /// after release, or the SDK's stale-generation, access or hit-validation failure.
    pub fn target(&self, hit: &Arc<FfiSearchHit>) -> Result<FfiSearchTarget, FfiSearchError> {
        self.ensure_open()?;
        if !Arc::ptr_eq(&self.identity, &hit.surface) {
            return Err(FfiSearchError::InvalidData);
        }
        let value = self.inner.target(&hit.inner.hit)?;
        Ok(FfiSearchTarget {
            account: value.account.into(),
            generation: value.generation.get(),
            channel_id: value.channel.to_string(),
            message_id: value.message.to_string(),
            created_at: value.created_at,
        })
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        let mut state = self.lock();
        state.query = None;
        self.inner.cancel();
    }
    /// Revokes this surface, cancels its current query and drops even unpolled observations.
    pub fn release(&self) {
        self.release.cancel();
        let mut state = self.lock();
        state.released = true;
        state.query = None;
        state.observations.cancel();
        self.inner.cancel();
    }
}
impl Drop for FfiSearch {
    fn drop(&mut self) {
        self.release.cancel();
        self.inner.cancel();
    }
}
#[uniffi::export]
impl FfiSession {
    /// Creates an independent shared search surface for this exact session incarnation.
    ///
    /// # Errors
    /// Returns `FfiError::Closed` if the captured account session has been revoked.
    pub fn open_search(&self) -> Result<Arc<FfiSearch>, FfiError> {
        if self.inner.is_closed() {
            return Err(FfiError::Closed);
        }
        Ok(Arc::new(FfiSearch {
            inner: ui::SearchService::new(self.inner.clone()),
            session: self.inner.clone(),
            identity: Arc::new(()),
            state: Mutex::new(State {
                released: false,
                query: None,
                observations: Observations::default(),
            }),
            release: tokio_util::sync::CancellationToken::new(),
        }))
    }
}
