//! A cache the server contradicts: a valid page that puts a message this channel's cached
//! history holds at another position (a server restored or reset). The channel's cached set is
//! replaced, as an outdated layout is; page validation stays in `merge`, publication in
//! `publication`.

use std::collections::BTreeSet;

use crate::{AccountCache, Generation};

use super::{
    HistoryError,
    model::{Entry, Model},
    ordering::Point,
    persistence::State,
};

impl Model {
    /// Whether a validated page puts a message this model holds at another position: the
    /// cache and the server disagree about the channel, not the page with itself.
    pub fn contradicts(&self, points: &[Point]) -> Result<bool, HistoryError> {
        for point in points {
            let key = point.key()?;
            if self
                .entries
                .get(&key.id_bytes())
                .and_then(|entry| entry.point.as_ref())
                .is_some_and(|existing| existing.key().ok() != Some(key))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// A change accepted while the contradicting page was on its way: newer than that request, so
/// neither the page nor the cache it replaces may overrule it.
enum Newer {
    /// A message removed since the request, with the revision it was removed at.
    Deleted([u8; 16], u64),
    /// A message the page does not hold (an arrival, or a cached row elsewhere) that was added or
    /// edited since. It keeps its place and every field revision.
    Live(Box<Entry>),
    /// A change to a message the page supplies a position for, or to one outside the timeline
    /// (an edit or embed update held for an unloaded row, a pin read before its creation): the
    /// change keeps its content and revisions. Where the page holds the message, its old position
    /// is dropped, which is what the page contradicted, and the page decides where it lies; any
    /// other keeps its own, which a later creation event promotes it at.
    Overlay([u8; 16], Box<Entry>),
}

impl Model {
    /// What this model accepted after `since` (the revision the request was made at). `paged` are
    /// the ids the contradicting page holds.
    fn newer_than(&self, since: u64, paged: &BTreeSet<[u8; 16]>) -> Vec<Newer> {
        let mut deleted = Vec::new();
        let mut kept = Vec::new();
        for (id, entry) in &self.entries {
            if entry.revision <= since {
                continue;
            }
            if entry.deleted {
                deleted.push(Newer::Deleted(*id, entry.revision));
            } else if entry.timeline && entry.message.is_some() && !paged.contains(id) {
                kept.push(Newer::Live(Box::new(entry.clone())));
            } else {
                let mut overlay = entry.clone();
                overlay.timeline = false;
                if paged.contains(id) {
                    overlay.point = None;
                }
                kept.push(Newer::Overlay(*id, Box::new(overlay)));
            }
        }
        // Removals first: a removed message is never revived by a later copy of it.
        deleted.extend(kept);
        deleted
    }

    /// Puts a change accepted after the request back into this (replacement) model.
    fn carry(&mut self, newer: Newer, generation: u64) -> Result<(), HistoryError> {
        match newer {
            Newer::Deleted(id, revision) => {
                let mut entry = Entry::empty(revision);
                entry.deleted = true;
                self.record_deletions(revision, vec![id]);
                self.entries.insert(id, entry);
                self.dirty.insert(id);
            }
            Newer::Live(entry) => {
                if let Some(message) = &entry.message {
                    let id = Self::id(message.id.as_deref().ok_or(HistoryError::InvalidPage)?)?;
                    self.live_message(message, generation, entry.revision)?;
                    // The arrival keeps what only its field changes say.
                    if let Some(carried) = self.entries.get_mut(&id) {
                        carried.embeds_revision = entry.embeds_revision;
                        carried.pending_embeds.clone_from(&entry.pending_embeds);
                        carried.edit.clone_from(&entry.edit);
                        carried
                            .pending_reactions
                            .clone_from(&entry.pending_reactions);
                        carried.own_reactions.clone_from(&entry.own_reactions);
                    }
                }
            }
            Newer::Overlay(id, entry) => {
                self.dirty.insert(id);
                self.entries.insert(id, *entry);
            }
        }
        Ok(())
    }
}

impl State {
    /// If the `points` of a valid server page contradict the cached history, replaces it (see
    /// [`Self::replace_contradicted`]). `since` is the revision the request was made at.
    pub async fn settle_contradiction(
        &mut self,
        cache: &AccountCache,
        points: &[Point],
        channel: [u8; 16],
        generation: Generation,
        since: u64,
    ) -> Result<(), HistoryError> {
        if self.model.contradicts(points)? {
            self.replace_contradicted(cache, channel, generation, since, points)
                .await?;
        }
        Ok(())
    }

    /// Replaces this channel's cached history with an empty set after the server returned a
    /// valid page the cache contradicts. Cached history is rebuildable; keeping it would refuse
    /// every later page of the channel. What this model accepted after `since` (a deletion, an
    /// edit, an arrival while the request ran) is carried into the replacement, so the page that
    /// follows merges under the usual precedence rules and cannot undo it. The model's revision
    /// keeps counting, so publications stay ordered.
    pub async fn replace_contradicted(
        &mut self,
        cache: &AccountCache,
        channel: [u8; 16],
        generation: Generation,
        since: u64,
        points: &[Point],
    ) -> Result<(), HistoryError> {
        let paged: BTreeSet<[u8; 16]> = points
            .iter()
            .filter_map(|point| {
                point
                    .key()
                    .ok()
                    .map(super::message_key::MessageKey::id_bytes)
            })
            .collect();
        let set_id = cache.history_authorize(channel, generation, true).await?;
        let newer = self.model.newer_than(since, &paged);
        let revision = self.model.revision;
        self.reset();
        self.model.revision = revision;
        self.set_id = Some(set_id);
        self.cache_instance = Some(cache.history_instance());
        self.authorized_generation = generation.get();
        self.retention_version = cache.retention_version(channel);
        for change in newer {
            self.model.carry(change, generation.get())?;
        }
        Ok(())
    }
}
