//! Original message source observation can outlive its timeline window; channel revocation still ends it.
use crate::{
    error::FfiError, history_records::FfiTimelineError, message::FfiMessage,
    subscription::PullStream, timeline::FfiTimeline,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;
/// Original history-message observation retained by a viewer independently of its timeline.
#[derive(uniffi::Object)]
pub struct FfiSourceMessageSubscription {
    stream: PullStream<Arc<sdk::Message>>,
}
impl FfiSourceMessageSubscription {
    pub(crate) fn new(observer: sdk::HistoryMessageObserver) -> Arc<Self> {
        Arc::new(Self {
            stream: PullStream::new(futures_util::stream::unfold(
                observer,
                |mut observer| async move {
                    let message = observer.next_message().await?;
                    Some((message, observer))
                },
            )),
        })
    }
}
#[uniffi::export]
impl FfiSourceMessageSubscription {
    /// Waits for a complete or embed-only replacement; `None` is terminal.
    /// The caller retains the message supplied when opening this observer as its initial image.
    /// An unchanged seed is not emitted again, matching the SDK's original source observation.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<Arc<FfiMessage>>, FfiError> {
        Ok(self.stream.next().await?.map(FfiMessage::from_arc))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiTimeline {
    /// Captures this message's original history incarnation. Explicitly owned by the viewer,
    /// independently of the timeline release, as defined by the shared SDK source observer.
    ///
    /// # Errors
    /// Returns `Released` if this window was released, or the shared history failure
    /// if the original message cannot be observed under this channel incarnation.
    pub async fn observe_source_message(
        &self,
        message: Arc<FfiMessage>,
    ) -> Result<Arc<FfiSourceMessageSubscription>, FfiTimelineError> {
        let inner = self.inner()?;
        let observer = inner.observe_message(Arc::clone(&message.inner)).await?;
        Ok(FfiSourceMessageSubscription::new(observer))
    }
}
