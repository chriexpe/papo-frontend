//! Lock-owned accepted raw snapshots, payload identity and sticky closure; public consumption lives in subscription.

use std::{collections::BTreeMap, sync::Arc};

use papo_api::wire::Message;
use tokio::sync::watch;

use crate::{CacheError, Generation};

use super::{
    HistoryClosedReason, HistoryError,
    channel::Channel,
    persistence::State,
    subscription::{HistoryChunk, HistorySnapshot, HistorySubscription, HistoryUpdate},
};

#[derive(Default)]
pub(super) struct Publication {
    pub closed: Option<HistoryClosedReason>,
    /// Access is unknown: nothing is admitted or delivered, but the accepted snapshot and
    /// cache incarnation are kept so a later grant resumes this same incarnation.
    quarantined: bool,
    pub snapshot: Option<Arc<HistorySnapshot>>,
    incarnation: Option<(Option<u64>, Option<i64>)>,
    payloads: BTreeMap<[u8; 16], Payload>,
    keys: imbl::Vector<super::message_key::MessageKey>,
    messages: imbl::Vector<Arc<Message>>,
    tombstones: imbl::HashSet<papo_api::Uuid>,
    revision: u64,
    pub(super) payload_bytes: usize,
    counters: Arc<super::diagnostics::Counters>,
    updates: Option<watch::Sender<HistoryUpdate>>,
    pins: super::pins::PinPublication,
}

#[derive(Clone)]
struct Payload {
    revision: u64,
    key: super::message_key::MessageKey,
    bytes: Arc<[u8]>,
    message: Arc<Message>,
}

pub(super) fn published_chunk(chunk: &super::model::Chunk) -> HistoryChunk {
    HistoryChunk {
        first: chunk.first.cursor(),
        last: chunk.last.cursor(),
        oldest_complete: chunk.oldest_complete,
        newest_complete: chunk.newest_complete,
        generation: (chunk.generation != 0).then_some(Generation(chunk.generation)),
        live_generation: (chunk.live_generation != 0).then_some(Generation(chunk.live_generation)),
        oldest_anchor: chunk
            .oldest_anchor
            .as_ref()
            .map(super::ordering::Point::cursor),
        newest_anchor: chunk
            .newest_anchor
            .as_ref()
            .map(super::ordering::Point::cursor),
    }
}

impl Publication {
    pub fn check(&self) -> Result<(), HistoryError> {
        if let Some(reason) = self.closed {
            return Err(HistoryError::Closed(reason));
        }
        if self.quarantined {
            return Err(HistoryError::AccessUnknown);
        }
        Ok(())
    }

    pub(super) fn accepts_snapshot(&self, snapshot: &Arc<HistorySnapshot>) -> bool {
        self.check().is_ok()
            && self
                .snapshot
                .as_ref()
                .is_some_and(|held| Arc::ptr_eq(held, snapshot))
    }

    pub(super) fn source_revision(&self) -> Option<super::message_source::SourceRevision> {
        Some((self.incarnation?, self.revision))
    }

    fn publish(&mut self, state: &State, generation: Generation) -> Result<(), HistoryError> {
        self.check()?;
        if self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.generation > generation)
        {
            return Err(crate::ClientError::Superseded.into());
        }
        self.counters = Arc::clone(&state.counters);
        let version = self.next_version(self.snapshot.as_ref().map(|snapshot| snapshot.version))?;
        let same = self.incarnation == Some((state.cache_instance, state.set_id))
            && self.snapshot.is_some();
        let committed = same
            && self.revision == state.committed_from
            && state.committed_revision == state.model.revision;
        let ids: Vec<_> = if committed {
            state.changed.clone()
        } else if same && !state.model.dirty.is_empty() {
            state.model.dirty.iter().copied().collect()
        } else if same && self.revision == state.model.revision {
            Vec::new()
        } else {
            self.payloads
                .keys()
                .copied()
                .chain(state.model.entries.keys().copied())
                .chain(self.tombstones.iter().map(|id| *id.as_bytes()))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        self.counters
            .publication_entries
            .fetch_add(ids.len() as u64, std::sync::atomic::Ordering::Relaxed);
        // A failed update may already have changed payloads. Keep the last accepted snapshot
        // readable and force the next publication to rebuild the applied-message index.
        self.incarnation = None;
        self.apply_changes(state, ids, same)?;
        let chunks: Vec<_> = state.model.chunks.iter().map(published_chunk).collect();
        let empty_complete =
            state.model.order.is_empty() && state.model.empty_generation == generation.get();
        let gaps =
            super::snapshot_query::published_gaps(&chunks, generation.get(), empty_complete)?;
        let pins = self
            .pins
            .publish(&state.model, generation.get(), |id, revision| {
                self.payloads
                    .get(&id)
                    .filter(|payload| payload.revision == revision)
                    .map(|payload| Arc::clone(&payload.message))
            });
        let snapshot = Arc::new(HistorySnapshot {
            version,
            pins,
            generation,
            messages: self.messages.clone(),
            tombstones: self.tombstones.clone(),
            chunks,
            gaps,
            empty_complete,
            server_live_complete: state.model.server_live_generation == generation.get(),
            live_arrival_start: (state.model.live_arrival_generation == generation.get())
                .then(|| {
                    state
                        .model
                        .live_arrival_floor
                        .as_ref()
                        .map(super::ordering::Point::cursor)
                })
                .flatten(),
        });
        self.revision = state.model.revision;
        self.incarnation = Some((state.cache_instance, state.set_id));
        self.snapshot = Some(Arc::clone(&snapshot));
        self.counters
            .publications
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.deliver(snapshot);
        Ok(())
    }

    fn apply_changes(
        &mut self,
        state: &State,
        ids: Vec<[u8; 16]>,
        same: bool,
    ) -> Result<(), HistoryError> {
        let mut ordered = ids
            .into_iter()
            .map(|id| {
                let key = state
                    .model
                    .entries
                    .get(&id)
                    .and_then(|entry| entry.point.as_ref())
                    .map(super::ordering::Point::key)
                    .transpose()?;
                Ok::<_, HistoryError>((key, id))
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Back-pagination should push a batch at the front, not repeatedly split and
        // rejoin the persistent tree at indexes 1..limit. Forward batches append in order.
        let prepend = self.keys.front().is_some_and(|first| {
            ordered
                .iter()
                .filter(|(_, id)| !self.payloads.contains_key(id))
                .filter_map(|(key, _)| *key)
                .all(|key| key < *first)
        });
        if prepend {
            ordered.sort_unstable_by(|a, b| b.cmp(a));
        } else {
            ordered.sort_unstable();
        }
        for (_, id) in ordered {
            self.apply_entry(state, id, same)?;
        }
        Ok(())
    }

    fn apply_entry(&mut self, state: &State, id: [u8; 16], same: bool) -> Result<(), HistoryError> {
        let uuid = papo_api::Uuid::from_bytes(id);
        if state
            .model
            .entries
            .get(&id)
            .is_some_and(|entry| entry.deleted)
        {
            if self.tombstones.insert(uuid).is_none() {
                self.payload_bytes = self.payload_bytes.saturating_add(16);
            }
        } else if self.tombstones.remove(&uuid).is_some() {
            self.payload_bytes = self.payload_bytes.saturating_sub(16);
        }

        let entry = state
            .model
            .entries
            .get(&id)
            .filter(|entry| entry.timeline && !entry.deleted);
        let Some(entry) = entry else {
            return self.remove_payload(id);
        };
        let message = entry.message.as_ref().ok_or(CacheError::InvalidData)?;
        let key = entry.point.as_ref().ok_or(CacheError::InvalidData)?.key()?;
        // A message never moves within one cache incarnation. A new one may hold it elsewhere:
        // the server contradicted the old cache, which was replaced.
        if !same && self.payloads.get(&id).is_some_and(|old| old.key != key) {
            self.remove_payload(id)?;
        }
        let previous = self.payloads.get(&id);
        if same && previous.is_some_and(|old| old.revision == entry.revision && old.key == key) {
            return Ok(());
        }
        let bytes = serde_json::to_vec(message).map_err(|_| CacheError::InvalidData)?;
        self.counters
            .publication_encodes
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let payload = if let Some(old) = previous.filter(|old| old.bytes.as_ref() == bytes) {
            Payload {
                revision: entry.revision,
                key,
                ..old.clone()
            }
        } else {
            Payload {
                revision: entry.revision,
                key,
                bytes: bytes.into(),
                message: Arc::new(message.clone()),
            }
        };
        if let Some(old) = previous {
            if old.key != key {
                return Err(CacheError::InvalidData.into());
            }
            let index = self
                .keys
                .binary_search(&key)
                .map_err(|_| CacheError::InvalidData)?;
            if !Arc::ptr_eq(&self.messages[index], &payload.message) {
                self.messages.set(index, Arc::clone(&payload.message));
            }
            self.payload_bytes = self.payload_bytes.saturating_sub(old.bytes.len());
        } else {
            let index = self
                .keys
                .binary_search(&key)
                .err()
                .ok_or(CacheError::InvalidData)?;
            self.keys.insert(index, key);
            self.messages.insert(index, Arc::clone(&payload.message));
        }
        self.payload_bytes = self.payload_bytes.saturating_add(payload.bytes.len());
        self.payloads.insert(id, payload);
        Ok(())
    }

    fn remove_payload(&mut self, id: [u8; 16]) -> Result<(), HistoryError> {
        if let Some(old) = self.payloads.remove(&id) {
            let index = self
                .keys
                .binary_search(&old.key)
                .map_err(|_| CacheError::InvalidData)?;
            self.keys.remove(index);
            self.messages.remove(index);
            self.payload_bytes = self.payload_bytes.saturating_sub(old.bytes.len());
        }
        Ok(())
    }

    /// Normal channel updates remain consecutive. A newly hydrated publication starts above
    /// every version accepted by this account, preventing old snapshot stamps from aliasing
    /// a same-generation model recreated after idle eviction, without retaining per-ID clocks.
    fn next_version(&self, previous: Option<u64>) -> Result<u64, HistoryError> {
        use std::sync::atomic::Ordering::Relaxed;
        if let Some(previous) = previous {
            let version = previous.checked_add(1).ok_or(HistoryError::InvalidPage)?;
            self.counters.version_high_water.fetch_max(version, Relaxed);
            Ok(version)
        } else {
            self.counters
                .version_high_water
                .try_update(Relaxed, Relaxed, |version| version.checked_add(1))
                .map(|previous| previous + 1)
                .map_err(|_| HistoryError::InvalidPage)
        }
    }

    fn deliver(&mut self, snapshot: Arc<HistorySnapshot>) {
        let update = HistoryUpdate::Reset(snapshot);
        if let Some(updates) = &self.updates {
            updates.send_replace(update);
        } else {
            self.updates = Some(watch::channel(update).0);
        }
    }

    fn restamp(&mut self, generation: Generation) -> Result<(), HistoryError> {
        self.check()?;
        let Some(previous) = &self.snapshot else {
            return Ok(());
        };
        if previous.generation > generation {
            return Err(crate::ClientError::Superseded.into());
        }
        if previous.generation == generation {
            return Ok(());
        }
        // A live edge proven in the previous generation is not evidence in this one.
        let gaps =
            super::snapshot_query::published_gaps(&previous.chunks, generation.get(), false)?;
        let snapshot = Arc::new(HistorySnapshot {
            version: self.next_version(Some(previous.version))?,
            generation,
            gaps,
            empty_complete: false,
            server_live_complete: false,
            live_arrival_start: None,
            // Pins fetched in the previous generation are not current in this one.
            pins: None,
            ..(**previous).clone()
        });
        self.snapshot = Some(Arc::clone(&snapshot));
        self.deliver(snapshot);
        Ok(())
    }

    pub fn close(&mut self, reason: HistoryClosedReason) {
        if self.closed.is_none() {
            self.closed = Some(reason);
            self.payloads.clear();
            self.keys.clear();
            self.messages.clear();
            self.tombstones.clear();
            self.payload_bytes = 0;
            self.snapshot = None;
            if let Some(updates) = &self.updates {
                updates.send_replace(HistoryUpdate::Closed(reason));
            }
        }
    }

    pub const fn is_closed(&self) -> bool {
        self.closed.is_some()
    }

    pub const fn set_quarantined(&mut self, quarantined: bool) {
        self.quarantined = quarantined;
    }

    fn subscribe(&self) -> Result<HistorySubscription, HistoryError> {
        self.check()?;
        let snapshot = self.snapshot.clone().ok_or(HistoryError::Unverified)?;
        let mut updates = self
            .updates
            .as_ref()
            .ok_or(HistoryError::Unverified)?
            .subscribe();
        updates.mark_unchanged();
        Ok(HistorySubscription { snapshot, updates })
    }
}

impl Channel {
    /// Caller holds the canonical state lock until publication finishes.
    pub fn publish(&self, state: &State, generation: Generation) -> Result<(), HistoryError> {
        self.publication
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .publish(state, generation)?;
        self.changes.send_replace(());
        Ok(())
    }

    /// Only cache incarnation or generation changes may replace an already accepted publication.
    pub fn initialize(&self, state: &State, generation: Generation) -> Result<(), HistoryError> {
        let mut publication = self
            .publication
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        publication.check()?;
        if publication.incarnation != Some((state.cache_instance, state.set_id))
            || publication.snapshot.is_none()
        {
            publication.publish(state, generation)?;
            self.changes.send_replace(());
        } else if publication
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.generation != generation)
        {
            publication.restamp(generation)?;
            self.changes.send_replace(());
        }
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.opens.load(std::sync::atomic::Ordering::Relaxed) > 0
            || self
                .publication
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .updates
                .as_ref()
                .is_some_and(|updates| updates.receiver_count() > 0)
    }

    pub(super) fn generation_changed(&self, generation: Generation) -> Result<(), HistoryError> {
        self.publication
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .restamp(generation)?;
        self.changes.send_replace(());
        Ok(())
    }

    pub fn subscribe(&self) -> Result<HistorySubscription, HistoryError> {
        self.publication
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .subscribe()
    }
}

impl super::HistoryStore {
    /// Resolves a held message against the exact readable publication the caller observed.
    /// A newer publication wakes reading again. Its payloads must not answer for this one.
    pub(crate) async fn published_key(
        &self,
        channel: papo_api::Uuid,
        observed: &Arc<HistorySnapshot>,
        id: papo_api::Uuid,
    ) -> Result<Option<crate::MessageKey>, super::InvalidMessageKey> {
        let Some(channel) = self.existing(channel).await else {
            return Ok(None);
        };
        {
            let publication = channel
                .publication
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if publication.check().is_err()
                || !publication
                    .snapshot
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, observed))
            {
                return Ok(None);
            }
            if publication.incarnation.is_some() {
                return Ok(publication
                    .payloads
                    .get(id.as_bytes())
                    .map(|payload| payload.key));
            }
        }
        // Construction of a newer snapshot failed partway through. Only the previously
        // accepted immutable image can answer until the index has been rebuilt.
        Ok(match observed.locate(id)? {
            super::LocatedMessage::Held { key, .. } => Some(key),
            super::LocatedMessage::Deleted | super::LocatedMessage::Unknown => None,
        })
    }
    /// Resolves one batch of requested authors in the observed chronological history.
    /// Detached pins and deleted rows cannot supply parent evidence.
    pub(crate) async fn held_authorship(
        &self,
        channel_id: papo_api::Uuid,
        observed: &HistorySnapshot,
        account_user: papo_api::Uuid,
        requested: &mut std::collections::HashMap<papo_api::Uuid, Option<bool>>,
    ) {
        // Limit work under the writer's publication lock to one normal history page.
        // A dense batch shares the canonical immutable key sequence instead.
        const DIRECT_PARENT_LIMIT: usize = 100;
        if requested.is_empty() {
            return;
        }
        let mut keys = None;
        if let Some(channel) = self.existing(channel_id).await {
            let publication = channel
                .publication
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if publication.check().is_err() {
                return;
            }
            if publication.incarnation.is_some()
                && publication
                    .snapshot
                    .as_ref()
                    .is_some_and(|current| std::ptr::eq(current.as_ref(), observed))
            {
                if requested.len() <= DIRECT_PARENT_LIMIT {
                    for (id, own) in requested {
                        *own = publication.payloads.get(id.as_bytes()).and_then(|p| {
                            super::authorship::authored_by_account(&p.message, account_user)
                        });
                    }
                    return;
                }
                keys = Some(publication.keys.clone());
            }
        }
        let mut remaining = requested.len();
        let mut keys = keys.as_ref().map(imbl::Vector::iter);
        for message in &observed.messages {
            let id = match &mut keys {
                Some(keys) => keys.next().map(|key| key.message_id),
                // A superseded or partially rebuilt publication cannot supply keys for the
                // observed snapshot. Scan those immutable payloads once.
                None => message.id.as_deref().and_then(|id| id.parse().ok()),
            };
            if let Some(own) = id.and_then(|id| requested.get_mut(&id)) {
                *own = super::authorship::authored_by_account(message, account_user);
                remaining -= 1;
                if remaining == 0 {
                    break;
                }
            }
        }
    }
}
