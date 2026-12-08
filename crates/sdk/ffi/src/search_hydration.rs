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
#[derive(Clone, uniffi::Enum)]
pub enum FfiDetachedMessageUpdate {
    Ready { message: Arc<FfiMessage> },
    Pending,
    Unavailable,
}
#[derive(uniffi::Object)]
pub struct FfiDetachedMessageRequest {
    inner: sdk::DetachedMessageRequest,
    key: sdk::MessageKey,
}
#[uniffi::export]
impl FfiDetachedMessageRequest {
    /// Examines at most four real pages in the SDK's bounded hydration budget.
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
    pub fn source(&self) -> Arc<FfiDetachedMessageSource> {
        Arc::new(FfiDetachedMessageSource {
            inner: self.inner.source(),
            key: self.key,
        })
    }
}
#[derive(uniffi::Object)]
pub struct FfiDetachedMessageSource {
    inner: sdk::DetachedMessageSource,
    key: sdk::MessageKey,
}
#[uniffi::export]
impl FfiDetachedMessageSource {
    pub fn is_current(&self) -> bool {
        self.inner.is_current()
    }
    /// Observes the admitted original after hydration, retaining its exact channel incarnation.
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
    pub fn hydrate(
        &self,
        hit: Arc<FfiSearchHit>,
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
