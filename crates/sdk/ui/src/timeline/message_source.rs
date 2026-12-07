//! Observation of one source message beyond a timeline window's lifetime. History owns
//! admission, deletion and publication. This stream retains only the source's channel handle.

use std::{ops::ControlFlow, sync::Arc};

use futures_util::{Stream, StreamExt, stream};
use papo_sdk::{HistoryError, HistorySnapshot, HistoryUpdate, Message, MessageKey};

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
        let history = self.inner.history.clone();
        let mut updates = history.subscribe_when_readable().await?.updates;
        updates.mark_changed();
        Ok(stream::unfold(
            (history, updates, None),
            move |(history, mut updates, mut last)| async move {
                loop {
                    updates.changed().await.ok()?;
                    let message = match &*updates.borrow_and_update() {
                        HistoryUpdate::Reset(snapshot) => match observed(snapshot, key) {
                            ControlFlow::Continue(message) => message,
                            ControlFlow::Break(()) => return None,
                        },
                        HistoryUpdate::Closed(_) => return None,
                        _ => continue,
                    };
                    if let Some(message) = message
                        && !last
                            .as_ref()
                            .is_some_and(|held| Arc::ptr_eq(held, &message))
                    {
                        last = Some(Arc::clone(&message));
                        return Some((message, (history, updates, last)));
                    }
                }
            },
        )
        .fuse())
    }
}

/// Tombstones end observation. Missing rows can reappear in a later publication.
fn observed(snapshot: &HistorySnapshot, key: MessageKey) -> ControlFlow<(), Option<Arc<Message>>> {
    let Ok(found) = snapshot.resolve(key) else {
        return ControlFlow::Continue(None);
    };
    if found.deleted {
        return ControlFlow::Break(());
    }
    let held = found
        .index
        .and_then(|i| snapshot.messages.get(i))
        .or_else(|| {
            snapshot
                .pins
                .as_ref()?
                .iter()
                .find(|message| MessageKey::from_message(message).ok() == Some(key))
        });
    ControlFlow::Continue(held.cloned())
}
