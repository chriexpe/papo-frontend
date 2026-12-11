//! A cache the server contradicts: a valid page that puts a message this channel's cached
//! history holds at another position (a server restored or reset). The channel's cached set is
//! replaced, as an outdated layout is; page validation stays in `merge`, publication in
//! `publication`.

use crate::{AccountCache, Generation};

use super::{HistoryError, model::Model, ordering::Point, persistence::State};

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

impl State {
    /// Replaces this channel's cached history with an empty set after the server returned a
    /// valid page the cache contradicts. Cached history is rebuildable; keeping it would refuse
    /// every later page of the channel. The model's revision keeps counting, so publications
    /// stay ordered.
    pub async fn replace_contradicted(
        &mut self,
        cache: &AccountCache,
        channel: [u8; 16],
        generation: Generation,
    ) -> Result<(), HistoryError> {
        let set_id = cache.history_authorize(channel, generation, true).await?;
        let revision = self.model.revision;
        self.reset();
        self.model.revision = revision;
        self.set_id = Some(set_id);
        self.cache_instance = Some(cache.history_instance());
        self.authorized_generation = generation.get();
        self.retention_version = cache.retention_version(channel);
        Ok(())
    }
}
