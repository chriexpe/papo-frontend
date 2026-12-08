//! Bounded resumable search hydration; detached payloads never become timeline/read evidence.
use crate::{
    error::FfiError,
    history_records::FfiTimelineError,
    message::FfiMessage,
    message_source::FfiSourceMessageSubscription,
    search::{FfiSearch, FfiSearchError},
    search_results::FfiSearchHit,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;
/// Result of one bounded hydration step for an original search hit.
#[derive(Clone, uniffi::Enum)]
pub enum FfiDetachedMessageUpdate {
    /// The original message payload was admitted by its channel source.
    Ready {
        /// Exact admitted message; it remains detached from timeline/read state.
        message: Arc<FfiMessage>,
    },
    /// The bounded page budget ended before resolution; another explicit batch may continue.
    Pending,
    /// Shared hydration cannot provide this target; no deletion or read claim is inferred.
    Unavailable,
}
/// Resumable shared hydration request retaining the original search-hit identity.
#[derive(uniffi::Object)]
pub struct FfiDetachedMessageRequest {
    inner: sdk::DetachedMessageRequest,
    key: sdk::MessageKey,
}
#[uniffi::export]
impl FfiDetachedMessageRequest {
    /// Examines at most four real pages in the SDK's bounded hydration budget.
    ///
    /// # Errors
    /// Returns the shared cancellation, stale-hit, access or session/request failure
    /// when this original target cannot be hydrated under its captured account.
    pub async fn next_batch(&self) -> Result<FfiDetachedMessageUpdate, FfiSearchError> {
        Ok(match self.inner.next_batch().await? {
            sdk::DetachedMessageUpdate::Ready(message) => FfiDetachedMessageUpdate::Ready {
                message: FfiMessage::from_arc(message),
            },
            sdk::DetachedMessageUpdate::Pending => FfiDetachedMessageUpdate::Pending,
            sdk::DetachedMessageUpdate::Unavailable => FfiDetachedMessageUpdate::Unavailable,
        })
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.inner.cancel();
    }
    /// Captures the original revocable channel source for an eventual hydrated viewer.
    pub fn source(&self) -> Arc<FfiDetachedMessageSource> {
        Arc::new(FfiDetachedMessageSource {
            inner: self.inner.source(),
            key: self.key,
        })
    }
}
/// Original account/channel authority retained independently of hydration polling.
#[derive(uniffi::Object)]
pub struct FfiDetachedMessageSource {
    inner: sdk::DetachedMessageSource,
    key: sdk::MessageKey,
}
#[uniffi::export]
impl FfiDetachedMessageSource {
    /// Whether this exact original account and channel incarnation is still current.
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.inner.is_current()
    }
    /// Observes the admitted original after hydration, retaining its exact channel incarnation.
    ///
    /// # Errors
    /// Returns `InvalidInput` for a different message key, or the shared history/session
    /// failure if the original channel source is revoked or unavailable.
    pub async fn observe(
        &self,
        message: Arc<FfiMessage>,
    ) -> Result<Arc<FfiSourceMessageSubscription>, FfiTimelineError> {
        if sdk::MessageKey::from_message(&message.inner).ok() != Some(self.key) {
            return Err(FfiTimelineError::InvalidInput);
        }
        let history = self.inner.history().await?;
        Ok(FfiSourceMessageSubscription::new(
            history
                .observe_message(self.key, Some(Arc::clone(&message.inner)))
                .await?,
        ))
    }
}
#[uniffi::export]
impl FfiSearch {
    /// Opens bounded shared hydration for a hit issued by this exact search surface.
    ///
    /// # Errors
    /// Returns a closed failure after release, invalid input for another surface's
    /// hit, or the SDK's original hit-validation, generation or account-access failure.
    pub fn hydrate(
        &self,
        hit: &Arc<FfiSearchHit>,
    ) -> Result<Arc<FfiDetachedMessageRequest>, FfiSearchError> {
        self.ensure_open()?;
        if !Arc::ptr_eq(&self.identity, &hit.surface) {
            return Err(FfiError::InvalidInput.into());
        }
        Ok(Arc::new(FfiDetachedMessageRequest {
            inner: self.session.hydrate_search_hit(&hit.inner.hit)?,
            key: hit.inner.key,
        }))
    }
}
