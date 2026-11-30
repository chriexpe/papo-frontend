//! Client-wide single-call lease across accounts, including `ReleasePending` device lock retention.

use crate::{AccountId, Uuid};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::{Notify, watch};

use super::model::{CallAttemptId, CallError};

/// Who holds the client-wide call: the one account, attempt and channel the client's call is on.
///
/// Absent while no call is active, also while an ended call's media is still draining.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveCallLease {
    /// Account owning the call.
    pub account: AccountId,
    /// Attempt owning the call.
    pub attempt: CallAttemptId,
    /// Voice channel of the call.
    pub channel: Uuid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LeaseState {
    Free,
    Active(ActiveCallLease),
    /// Previous call ended and is draining its media lease; `next` may already be queued for same-account switch.
    Draining {
        draining: CallAttemptId,
        active: Option<ActiveCallLease>,
    },
    /// Previous media teardown missed its deadline; hardware lease stays held until `Drained` arrives.
    ReleasePending {
        attempt: CallAttemptId,
    },
}

/// Coordinates the client-wide single-call lease and monotonic attempt allocation.
pub(crate) struct ClientCallLease {
    next_attempt: AtomicU64,
    state: Mutex<LeaseState>,
    drain_notify: Notify,
    /// `active()` as last published; a read-only view of `state`, sent under its lock.
    /// Taken when the client closes, so every holder stream ends with it.
    holder: Mutex<Option<watch::Sender<Option<ActiveCallLease>>>>,
}

impl Default for ClientCallLease {
    fn default() -> Self {
        Self {
            next_attempt: AtomicU64::new(1),
            state: Mutex::new(LeaseState::Free),
            drain_notify: Notify::new(),
            holder: Mutex::new(Some(watch::Sender::new(None))),
        }
    }
}

fn holder_of(state: LeaseState) -> Option<ActiveCallLease> {
    match state {
        LeaseState::Active(lease) => Some(lease),
        LeaseState::Draining { active, .. } => active,
        LeaseState::Free | LeaseState::ReleasePending { .. } => None,
    }
}

impl ClientCallLease {
    /// Allocates a fresh, never-reused `CallAttemptId`.
    pub(crate) fn allocate_attempt(&self) -> CallAttemptId {
        CallAttemptId::from_raw(self.next_attempt.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns the currently active `(account, attempt, channel)` if any.
    pub(crate) fn active(&self) -> Option<ActiveCallLease> {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        holder_of(*guard)
    }

    /// Watches who holds the call: the latest holder, after every lease transition. Once the
    /// client has closed, the receiver is already closed.
    pub(crate) fn subscribe_holder(&self) -> watch::Receiver<Option<ActiveCallLease>> {
        let holder = self
            .holder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match holder.as_ref() {
            Some(sender) => sender.subscribe(),
            None => watch::channel(None).1,
        }
    }

    /// Closes the holder watch: the client is closing.
    pub(crate) fn close_holder(&self) {
        self.holder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }

    /// Publishes the holder after a transition; called with the state lock held, so updates
    /// can't be reordered between two transitions.
    fn publish(&self, state: LeaseState) {
        let holder = holder_of(state);
        if let Some(sender) = self
            .holder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            sender.send_if_modified(|current| {
                let changed = *current != holder;
                *current = holder;
                changed
            });
        }
    }

    /// Returns true if a previous attempt's media release timed out and is still pending.
    pub(crate) fn is_release_pending(&self) -> bool {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        matches!(*guard, LeaseState::ReleasePending { .. })
    }

    /// Attempts to claim the client lease for `account` joining `channel`.
    ///
    /// Same-account re-join replaces the active attempt immediately while preserving any
    /// in-flight media drain handle so the new attempt waits for devices before `start()`.
    pub(crate) fn acquire(
        &self,
        account: AccountId,
        channel: Uuid,
        previous_needs_drain: Option<CallAttemptId>,
    ) -> Result<(CallAttemptId, Option<CallAttemptId>), CallError> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match *guard {
            LeaseState::ReleasePending { .. } => Err(CallError::ReleasePending),
            LeaseState::Active(current) if current.account != account => Err(CallError::Busy),
            LeaseState::Draining {
                active: Some(current),
                ..
            } if current.account != account => Err(CallError::Busy),
            LeaseState::Free | LeaseState::Active(_) => {
                let attempt = self.allocate_attempt();
                let next = ActiveCallLease {
                    account,
                    attempt,
                    channel,
                };
                *guard = if let Some(draining) = previous_needs_drain {
                    LeaseState::Draining {
                        draining,
                        active: Some(next),
                    }
                } else {
                    LeaseState::Active(next)
                };
                self.publish(*guard);
                Ok((attempt, previous_needs_drain))
            }
            LeaseState::Draining { draining, .. } => {
                let attempt = self.allocate_attempt();
                let next = ActiveCallLease {
                    account,
                    attempt,
                    channel,
                };
                let wait_for = previous_needs_drain.unwrap_or(draining);
                *guard = LeaseState::Draining {
                    draining: wait_for,
                    active: Some(next),
                };
                self.publish(*guard);
                Ok((attempt, Some(wait_for)))
            }
        }
    }

    /// Marks an active attempt as ended, transitioning to `Draining` (if media was started) or `Free`.
    pub(crate) fn begin_end(&self, attempt: CallAttemptId, needs_drain: bool) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let notify = match *guard {
            LeaseState::Active(current) if current.attempt == attempt => {
                *guard = if needs_drain {
                    LeaseState::Draining {
                        draining: attempt,
                        active: None,
                    }
                } else {
                    LeaseState::Free
                };
                !needs_drain
            }
            LeaseState::Draining {
                draining,
                active: Some(current),
            } if current.attempt == attempt => {
                *guard = LeaseState::Draining {
                    draining: if needs_drain { attempt } else { draining },
                    active: None,
                };
                false
            }
            _ => false,
        };
        self.publish(*guard);
        drop(guard);
        if notify {
            self.drain_notify.notify_waiters();
        }
    }

    /// Marks `attempt`'s media teardown as completely drained.
    pub(crate) fn mark_drained(&self, attempt: CallAttemptId) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let changed = match *guard {
            LeaseState::Draining { draining, active } if draining == attempt => {
                *guard = match active {
                    Some(lease) => LeaseState::Active(lease),
                    None => LeaseState::Free,
                };
                true
            }
            LeaseState::ReleasePending { attempt: stuck } if stuck == attempt => {
                *guard = LeaseState::Free;
                true
            }
            _ => false,
        };
        self.publish(*guard);
        drop(guard);
        if changed {
            self.drain_notify.notify_waiters();
        }
    }

    /// Records that `attempt` missed its drain deadline; keeps hardware lease locked until drained.
    pub(crate) fn mark_release_pending(&self, attempt: CallAttemptId) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match *guard {
            LeaseState::Draining { draining, .. } if draining == attempt => {
                *guard = LeaseState::ReleasePending { attempt };
            }
            LeaseState::Active(current) if current.attempt == attempt => {
                *guard = LeaseState::ReleasePending { attempt };
            }
            _ => {}
        }
        self.publish(*guard);
        drop(guard);
        self.drain_notify.notify_waiters();
    }

    /// Waits until `attempt` is no longer draining (either drained or transitioned to `ReleasePending`).
    pub(crate) async fn wait_drained(&self, attempt: CallAttemptId) -> Result<(), CallError> {
        loop {
            let notified = self.drain_notify.notified();
            {
                let guard = self
                    .state
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                match *guard {
                    LeaseState::ReleasePending { attempt: stuck } if stuck == attempt => {
                        return Err(CallError::ReleasePending);
                    }
                    LeaseState::Draining { draining, .. } if draining == attempt => {}
                    LeaseState::Active(current) if current.attempt == attempt => {}
                    _ => return Ok(()),
                }
            }
            notified.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ActiveCallLease, ClientCallLease};
    use crate::{AccountId, ServerAddress, Uuid};

    fn account(n: u128) -> AccountId {
        let server = ServerAddress::parse("https://voice.example").unwrap().id();
        AccountId::new(server, Uuid::from_u128(n))
    }

    #[test]
    fn the_published_holder_follows_every_lease_transition() {
        let lease = ClientCallLease::default();
        let holder = lease.subscribe_holder();
        let (alice, bob, channel) = (account(1), account(2), Uuid::from_u128(9));
        assert_eq!(*holder.borrow(), None);

        let (first, _) = lease.acquire(alice, channel, None).unwrap();
        let held = |attempt| {
            Some(ActiveCallLease {
                account: alice,
                attempt,
                channel,
            })
        };
        assert_eq!(*holder.borrow(), held(first));

        // A same-account rejoin is held at once, even while the first call drains.
        let (second, wait) = lease.acquire(alice, channel, Some(first)).unwrap();
        assert_eq!(wait, Some(first));
        assert_eq!(*holder.borrow(), held(second));
        lease.mark_drained(first);
        assert_eq!(*holder.borrow(), held(second));

        // Another account can't take it; nothing is published for the refusal.
        assert!(lease.acquire(bob, channel, None).is_err());
        assert_eq!(*holder.borrow(), held(second));

        // Ending clears the holder while media drains, and stays clear once drained.
        lease.begin_end(second, true);
        assert_eq!(*holder.borrow(), None);
        lease.mark_drained(second);
        assert_eq!(*holder.borrow(), None);

        // A stuck drain is not a call either.
        let (third, _) = lease.acquire(bob, channel, None).unwrap();
        lease.begin_end(third, true);
        lease.mark_release_pending(third);
        assert_eq!(*holder.borrow(), None);
    }
}
