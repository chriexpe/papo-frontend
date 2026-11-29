//! One download per account, connection generation and representation at a time (a flight).
//! A request for a representation already downloading waits on that flight instead of starting
//! another, and gets the same outcome. The registration is also the fence against stale bytes:
//! every invalidation (a denial, damaged content, a cleared account, a changed picture) ends the
//! registrations it concerns while it holds the media gate, and a flight stores its bytes only
//! if, under that same gate, it is still registered. A flight gives up waiting for admission or
//! downloading once no request waits on it; storing what it downloaded is never cut short.
//!
//! Owns only who waits on which download. The download, the admission and the reference commit
//! are `service`'s.

use super::{MediaData, MediaError, MediaSource, index};
use crate::{AccountId, Generation};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use tokio::sync::watch;

/// What the requests waiting on a flight see.
#[derive(Clone)]
pub(super) enum Landing {
    /// Still downloading.
    Pending,
    /// The download ended with this outcome.
    Landed(Result<MediaData, MediaError>),
    /// Invalidated, or let go, before it landed: the request looks again (the disk, else a new
    /// flight).
    Retry,
}

/// Account, generation and representation, as the media index keys them.
type Key = (Vec<u8>, Generation, Vec<u8>);

struct Registration {
    id: u64,
    account: AccountId,
    source: MediaSource,
    landing: watch::Sender<Landing>,
}

#[derive(Default)]
struct Registered {
    last_id: u64,
    flights: HashMap<Key, Registration>,
}

/// The registered flights of one client.
#[derive(Clone, Default)]
pub(super) struct Flights(Arc<Mutex<Registered>>);

/// A request's place in a flight.
pub(super) enum Joined {
    /// No flight was running: this request starts one, which its caller must download.
    Started(Flight, watch::Receiver<Landing>),
    /// A flight is running: this request waits on it.
    Waiting(watch::Receiver<Landing>),
}

/// The downloading side of one registration. Dropping it without [`Flight::land`] tells every
/// waiter to look again.
pub(super) struct Flight {
    flights: Flights,
    key: Key,
    id: u64,
    landing: watch::Sender<Landing>,
}

impl Flights {
    fn lock(&self) -> MutexGuard<'_, Registered> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Joins the flight for `source` as `account` sees it at `generation`, or registers one.
    /// # Errors
    /// Returns invalid data when `source` cannot be keyed.
    pub(super) fn join(
        &self,
        account: AccountId,
        generation: Generation,
        source: &MediaSource,
    ) -> Result<Joined, MediaError> {
        let key = (
            index::account_key(account),
            generation,
            index::source_key(source)?,
        );
        let mut registered = self.lock();
        if let Some(registration) = registered.flights.get(&key) {
            return Ok(Joined::Waiting(registration.landing.subscribe()));
        }
        registered.last_id += 1;
        let id = registered.last_id;
        let (landing, waiting) = watch::channel(Landing::Pending);
        registered.flights.insert(
            key.clone(),
            Registration {
                id,
                account,
                source: source.clone(),
                landing: landing.clone(),
            },
        );
        Ok(Joined::Started(
            Flight {
                flights: self.clone(),
                key,
                id,
                landing,
            },
            waiting,
        ))
    }

    /// Ends `account`'s registrations whose representation `ended` names, at every generation;
    /// their waiters look again, and their downloads store nothing. Call it under the media
    /// gate, with the change it fences.
    pub(super) fn end(&self, account: AccountId, ended: impl Fn(&MediaSource) -> bool) {
        self.lock().flights.retain(|_, registration| {
            let keep = registration.account != account || !ended(&registration.source);
            if !keep {
                registration.landing.send_replace(Landing::Retry);
            }
            keep
        });
    }
}

impl Flight {
    /// Whether this flight is still registered: its bytes may be stored. Ask under the media
    /// gate and land before releasing it, so no invalidation falls between.
    pub(super) fn is_current(&self) -> bool {
        self.flights
            .lock()
            .flights
            .get(&self.key)
            .is_some_and(|registration| registration.id == self.id)
    }

    /// Resolves once no request waits on this flight, ending its registration then; a request
    /// that joins meanwhile keeps it going.
    pub(super) async fn unwanted(&self) {
        loop {
            self.landing.closed().await;
            let mut registered = self.flights.lock();
            if self.landing.receiver_count() == 0 {
                Self::unregister(&mut registered, &self.key, self.id);
                return;
            }
        }
    }

    /// Hands `outcome` to every waiter and ends the registration. A flight already ended by an
    /// invalidation lands nothing: its waiters were told to look again.
    pub(super) fn land(self, outcome: Result<MediaData, MediaError>) {
        let mut registered = self.flights.lock();
        if Self::unregister(&mut registered, &self.key, self.id) {
            self.landing.send_replace(Landing::Landed(outcome));
        }
    }

    fn unregister(registered: &mut Registered, key: &Key, id: u64) -> bool {
        let current = registered
            .flights
            .get(key)
            .is_some_and(|registration| registration.id == id);
        if current {
            registered.flights.remove(key);
        }
        current
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        let mut registered = self.flights.lock();
        if Self::unregister(&mut registered, &self.key, self.id) {
            self.landing.send_replace(Landing::Retry);
        }
    }
}

/// What the flight `waiting` watches ends with: its outcome, or none when the request should
/// look again.
pub(super) async fn landed(
    mut waiting: watch::Receiver<Landing>,
) -> Option<Result<MediaData, MediaError>> {
    loop {
        match &*waiting.borrow_and_update() {
            Landing::Pending => {}
            Landing::Landed(outcome) => return Some(outcome.clone()),
            Landing::Retry => return None,
        }
        if waiting.changed().await.is_err() {
            return None;
        }
    }
}
