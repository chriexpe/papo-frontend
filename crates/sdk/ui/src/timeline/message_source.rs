//! Observation of one source message beyond a timeline window's lifetime. History owns
//! admission, deletion and publication. This stream retains only the source's channel handle.

use std::sync::Arc;

use futures_util::{Stream, StreamExt, stream};
use papo_sdk::{HistoryError, HistoryMessageObserver, Message, MessageKey};

use super::Timeline;

impl Timeline {
    /// Follows one exact key in this window's channel incarnation. Yields its current held
    /// payload and subsequent replacements. An unknown or evicted row waits for evidence.
    /// A tombstone, channel revocation or session closure ends the stream permanently.
    /// Dropping the window does not end a consumer's observation.
    ///
    /// # Errors
    /// The initial subscription must still be admitted by the window's history owner.
    pub async fn follow_message(
        &self,
        key: MessageKey,
    ) -> Result<impl Stream<Item = Arc<Message>> + Send + use<>, HistoryError> {
        let observer = self.inner.history.observe_message(key, None).await?;
        Ok(stream::unfold(observer, |mut observer| async move {
            let message = observer.next_message().await?;
            Some((message, observer))
        })
        .fuse())
    }

    /// Follows the displayed source through complete and embed-only updates, including
    /// those received after its chronological row has left the cache.
    ///
    /// # Errors
    /// Returns the history owner's admission or identity error.
    pub async fn observe_message(
        &self,
        message: Arc<Message>,
    ) -> Result<HistoryMessageObserver, HistoryError> {
        let key = MessageKey::from_message(&message).map_err(|_| HistoryError::InvalidPage)?;
        self.inner.history.observe_message(key, Some(message)).await
    }
}
