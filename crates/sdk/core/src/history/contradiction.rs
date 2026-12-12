//! A cache the server contradicts: a valid page that puts a message this channel's cached
//! history holds at another position (a server restored or reset). The channel's cached set is
//! replaced, as an outdated layout is; page validation stays in `merge`, publication in
//! `publication`.

use papo_api::wire::Message;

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
    /// A message that arrived or was edited since, with the revision it arrived at.
    Live(Box<Message>, u64),
}

impl Model {
    /// What this model accepted after `since` (the revision the request was made at).
    fn newer_than(&self, since: u64) -> Vec<Newer> {
        let mut deleted = Vec::new();
        let mut live = Vec::new();
        for (id, entry) in &self.entries {
            if entry.revision <= since {
                continue;
            }
            if entry.deleted {
                deleted.push(Newer::Deleted(*id, entry.revision));
            } else if entry.timeline
                && let Some(message) = &entry.message
            {
                live.push(Newer::Live(Box::new(message.clone()), entry.revision));
            }
        }
        // Removals first: a removed message is never revived by a live copy of it.
        deleted.extend(live);
        deleted
    }

    /// Puts a change accepted after the request back into this (replacement) model.
    fn carry(&mut self, newer: Newer, generation: u64) -> Result<(), HistoryError> {
        match newer {
            Newer::Deleted(id, revision) => {
                // Only the removal is kept: the position the cache gave the message is what the
                // server contradicted.
                let mut entry = Entry::empty(revision);
                entry.deleted = true;
                self.record_deletions(revision, vec![id]);
                self.entries.insert(id, entry);
                self.dirty.insert(id);
            }
            Newer::Live(message, revision) => self.live_message(&message, generation, revision)?,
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
            self.replace_contradicted(cache, channel, generation, since)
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
    ) -> Result<(), HistoryError> {
        let set_id = cache.history_authorize(channel, generation, true).await?;
        let newer = self.model.newer_than(since);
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
