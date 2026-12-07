//! One message bound to an admitted channel incarnation. A detached payload is kept by
//! the observer alone. Complete messages and embed-only changes come from accepted history.

use std::sync::Arc;

use tokio::sync::watch;

use super::{HistoryError, HistoryHandle, HistorySnapshot, HistoryUpdate, MessageKey};
use crate::Message;

/// Observation of a single source. Dropping it releases the channel and subscription.
pub struct HistoryMessageObserver {
    history: HistoryHandle,
    updates: watch::Receiver<HistoryUpdate>,
    key: MessageKey,
    held: Option<Arc<Message>>,
    ended: bool,
    embeds: Option<(Option<u64>, Option<i64>, u64)>,
}

impl HistoryHandle {
    /// Observes changes to one exact source key. A detached or previously displayed message
    /// supplies a base for embed-only events after its full payload has left history.
    /// This does not fetch a page, alter coverage, or advance a reading position.
    ///
    /// # Errors
    /// Returns an invalid seed, permanent closure or local subscription error.
    pub async fn observe_message(
        &self,
        key: MessageKey,
        initial: Option<Arc<Message>>,
    ) -> Result<HistoryMessageObserver, HistoryError> {
        if let Some(message) = &initial
            && (MessageKey::from_message(message).ok() != Some(key)
                || message.channel_id.as_deref().and_then(|id| id.parse().ok())
                    != Some(self.channel()))
        {
            return Err(HistoryError::InvalidPage);
        }
        let mut updates = self.subscribe_when_readable().await?.updates;
        updates.mark_changed();
        Ok(HistoryMessageObserver {
            history: self.clone(),
            updates,
            key,
            held: initial,
            ended: false,
            embeds: None,
        })
    }
}

impl HistoryMessageObserver {
    /// Waits for a replacement. A tombstone or source closure ends observation. An
    /// unknown row or temporary quarantine keeps the previous source until new evidence.
    pub async fn next_message(&mut self) -> Option<Arc<Message>> {
        while !self.ended {
            if self.updates.changed().await.is_err() {
                self.ended = true;
                break;
            }
            let snapshot = match self.updates.borrow_and_update().clone() {
                HistoryUpdate::Closed(_) => {
                    self.ended = true;
                    break;
                }
                HistoryUpdate::Reset(snapshot) => snapshot,
            };
            let state = self.history.channel.state.lock().await;
            let publication = self
                .history
                .channel
                .publication
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !publication.represents(&state, &snapshot) {
                continue;
            }
            if snapshot.tombstones.contains(&self.key.message_id) {
                self.ended = true;
                break;
            }
            let entry = state.model.entries.get(self.key.message_id.as_bytes());
            let previous = self.embeds;
            self.embeds =
                entry.map(|entry| (state.cache_instance, state.set_id, entry.embeds_revision));
            let message = if let Some(message) = published_message(&snapshot, self.key) {
                if self
                    .held
                    .as_ref()
                    .is_some_and(|old| Arc::ptr_eq(old, &message))
                {
                    continue;
                }
                message
            } else if let Some(entry) = entry
                && entry
                    .point
                    .as_ref()
                    .is_none_or(|point| point.key().ok() == Some(self.key))
                && previous != self.embeds
                && let Some(embeds) = &entry.pending_embeds
                && let Some(held) = &self.held
            {
                let mut message = (**held).clone();
                message.embeds = Some(embeds.clone());
                Arc::new(message)
            } else {
                continue;
            };
            self.held = Some(message.clone());
            return Some(message);
        }
        None
    }
}

fn published_message(snapshot: &HistorySnapshot, key: MessageKey) -> Option<Arc<Message>> {
    let found = snapshot.resolve(key).ok()?;
    found
        .index
        .and_then(|i| snapshot.messages.get(i))
        .or_else(|| {
            snapshot
                .pins
                .as_ref()?
                .iter()
                .find(|message| MessageKey::from_message(message).ok() == Some(key))
        })
        .cloned()
}
