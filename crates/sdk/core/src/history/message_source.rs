//! One message bound to an admitted channel incarnation. A detached payload is kept by
//! the observer alone. Complete messages and embed-only changes come from accepted history.

use papo_api::wire::Embed;
use std::sync::Arc;

use tokio::sync::watch;

use super::{HistoryError, HistoryHandle, HistorySnapshot, HistoryUpdate, MessageKey};
use crate::Message;

pub(super) type SourceRevision = ((Option<u64>, Option<i64>), u64);

/// Observation of a single source. Dropping it releases the channel and subscription.
pub struct HistoryMessageObserver {
    history: HistoryHandle,
    updates: watch::Receiver<HistoryUpdate>,
    key: MessageKey,
    held: Option<Arc<Message>>,
    ended: bool,
    source_revision: Option<SourceRevision>,
    observed: Option<u64>,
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
        let updates = self.subscribe_when_readable().await?.updates;
        Ok(HistoryMessageObserver {
            history: self.clone(),
            updates,
            key,
            held: initial,
            ended: false,
            source_revision: None,
            observed: None,
        })
    }
}

impl HistoryMessageObserver {
    /// Waits for a replacement. A tombstone or source closure ends observation. An
    /// unknown row or temporary quarantine keeps the previous source until new evidence.
    pub async fn next_message(&mut self) -> Option<Arc<Message>> {
        while !self.ended {
            // A canceled poll may be resumed after a contended embed lookup. Mark the
            // version complete only after reading the evidence, so nothing is skipped.
            let seen = self.observed;
            let snapshot = if let Ok(update) = self
                .updates
                .wait_for(|update| match update {
                    HistoryUpdate::Reset(snapshot) => seen != Some(snapshot.version),
                    HistoryUpdate::Closed(_) => true,
                })
                .await
            {
                match &*update {
                    HistoryUpdate::Reset(snapshot) => snapshot.clone(),
                    HistoryUpdate::Closed(_) => {
                        self.ended = true;
                        break;
                    }
                }
            } else {
                self.ended = true;
                break;
            };
            if snapshot.tombstones.contains(&self.key.message_id) {
                self.ended = true;
                break;
            }
            let message = if let Some(message) = published_message(&snapshot, self.key) {
                // The raw payload is already immutable. The canonical state writer must
                // never wait for an idle observer to poll a pending stream again.
                let publication = self
                    .history
                    .channel
                    .publication
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if publication.accepts_snapshot(&snapshot) {
                    if let Some(revision) = publication.source_revision() {
                        self.source_revision = Some(revision);
                    }
                    Some(message)
                } else {
                    None
                }
            } else if let Some(held) = &self.held
                && let Some((stamp, embeds)) = self
                    .history
                    .source_embeds(snapshot.clone(), self.key, self.source_revision)
                    .await
            {
                self.source_revision = Some(stamp);
                let mut message = (**held).clone();
                message.embeds = Some(embeds);
                Some(Arc::new(message))
            } else {
                None
            };
            self.observed = Some(snapshot.version);
            if let Some(message) = message
                && !self
                    .held
                    .as_ref()
                    .is_some_and(|previous| Arc::ptr_eq(previous, &message))
            {
                self.held = Some(message.clone());
                return Some(message);
            }
        }
        None
    }
}

impl HistoryHandle {
    async fn source_embeds(
        &self,
        snapshot: Arc<HistorySnapshot>,
        key: MessageKey,
        previous: Option<SourceRevision>,
    ) -> Option<(SourceRevision, Vec<Embed>)> {
        if let Ok(state) = self.channel.state.try_lock() {
            return self
                .channel
                .accepted_embeds(&state, &snapshot, key, previous);
        }
        // Only the SDK executor can queue for the fair writer mutex. A caller may
        // legally stop polling its stream immediately after the first Pending.
        let channel = self.channel.clone();
        let canceled = self.session.inner.root.clone();
        self.session
            .client
            .dispatch(async move {
                tokio::select! {
                    biased;
                    () = canceled.cancelled() => Ok(None),
                    state = channel.state.lock() => Ok(channel.accepted_embeds(&state, &snapshot, key, previous)),
                }
            })
            .await
            .ok()
            .flatten()
    }
}

impl super::channel::Channel {
    fn accepted_embeds(
        &self,
        state: &super::persistence::State,
        snapshot: &Arc<HistorySnapshot>,
        key: MessageKey,
        previous: Option<SourceRevision>,
    ) -> Option<(SourceRevision, Vec<Embed>)> {
        let publication = self
            .publication
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !publication.accepts_snapshot(snapshot) {
            return None;
        }
        let (incarnation, revision) = publication.source_revision()?;
        if incarnation != (state.cache_instance, state.set_id) || revision != state.model.revision {
            return None;
        }
        let entry = state.model.entries.get(key.message_id.as_bytes())?;
        if entry
            .point
            .as_ref()
            .is_some_and(|point| point.key().ok() != Some(key))
            || previous
                .is_some_and(|(last, rev)| incarnation == last && entry.embeds_revision <= rev)
        {
            return None;
        }
        Some((
            (incarnation, entry.embeds_revision),
            entry.pending_embeds.clone()?,
        ))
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
