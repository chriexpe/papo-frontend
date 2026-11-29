//! Which avatars this launch has already fetched, so the SDK refetches each one once per launch
//! and consumers keep no refresh bookkeeping of their own. A launch is the media store's life.
//!
//! Owns only that record. The fetch is `service`'s; the server icon needs none, since the
//! server's metadata read keeps it.

use super::{MediaSource, index};
use crate::{AccountId, Generation};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

/// Whether `source` changes without changing its key and is refetched once per launch.
pub(super) fn per_launch(source: &MediaSource) -> bool {
    matches!(
        source,
        MediaSource::UserAvatar { .. } | MediaSource::WebhookAvatar { .. }
    )
}

/// Account and representation, as the media index keys them.
type Key = (Vec<u8>, Vec<u8>);

/// How this launch's fetch of one avatar went.
#[derive(Clone, Copy)]
enum Fetched {
    /// Fetched, or being fetched: not again this launch.
    Yes,
    /// It failed on this connection without saying the picture is gone: the next connection
    /// tries again, not every read on this one.
    FailedOn(Generation),
}

/// The avatars fetched this launch, by account.
#[derive(Clone, Default)]
pub(super) struct Refreshes(Arc<Mutex<HashMap<Key, Fetched>>>);

impl Refreshes {
    fn key(account: AccountId, source: &MediaSource) -> Option<Key> {
        per_launch(source)
            .then(|| index::source_key(source).ok())
            .flatten()
            .map(|source| (index::account_key(account), source))
    }

    /// Records that this launch fetches `source` for `account` on connection `generation`.
    /// False when it already did, when it failed on this same connection, or when `source` is
    /// not refetched per launch.
    pub(super) fn claim(
        &self,
        account: AccountId,
        generation: Generation,
        source: &MediaSource,
    ) -> bool {
        let Some(key) = Self::key(account, source) else {
            return false;
        };
        let mut fetched = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let free = match fetched.get(&key) {
            None => true,
            Some(Fetched::FailedOn(failed)) => *failed != generation,
            Some(Fetched::Yes) => false,
        };
        if free {
            fetched.insert(key, Fetched::Yes);
        }
        free
    }

    /// The fetch on `generation` failed without saying the picture is gone: the next
    /// connection tries again.
    pub(super) fn failed(&self, account: AccountId, generation: Generation, source: &MediaSource) {
        if let Some(key) = Self::key(account, source) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key, Fetched::FailedOn(generation));
        }
    }
}
