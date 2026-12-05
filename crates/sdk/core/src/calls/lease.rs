//! Client-wide single-call lease across accounts, including `ReleasePending` device lock retention.

use crate::{AccountId, Uuid};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::{Notify, watch};

use super::model::{CallAttemptId, CallEndReason, CallError};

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

/// How the client's last call ended: the attempt the lease held and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallEnding {
    /// Account the call was on.
    pub account: AccountId,
    /// The attempt that ended; a client's dismissal of this ending is keyed by it.
    pub attempt: CallAttemptId,
    /// Voice channel the call was in, to offer joining it again.
    pub channel: Uuid,
    /// Why it ended.
    pub reason: CallEndReason,
}

/// The client's one call as the lease knows it: who holds it, and how the last one ended.
///
/// `ended` is kept until the next attempt takes the lease, so an attempt that fails before
/// anyone looks still leaves its ending. A switch to another call is never recorded as one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClientCallStatus {
    /// The account, attempt and channel holding the call, if one is under way.
    pub holder: Option<ActiveCallLease>,
    /// The last attempt's ending, until another attempt starts.
    pub ended: Option<CallEnding>,
}

/// What a lease transition does to the published ending.
#[derive(Clone, Copy)]
enum Ending {
    Keep,
    Clear,
    Record(CallEnding),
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
    /// `active` is a replacement that was waiting for that drain: it still holds the call until
    /// it ends (it fails as `ReleasePending`), so that ending is recorded like any other.
    ReleasePending {
        attempt: CallAttemptId,
        active: Option<ActiveCallLease>,
    },
}

/// Coordinates the client-wide single-call lease and monotonic attempt allocation.
pub(crate) struct ClientCallLease {
    next_attempt: AtomicU64,
    state: Mutex<LeaseState>,
    drain_notify: Notify,
    /// `active()` and the last ending as published; a read-only view of `state`, sent under
    /// its lock. Taken when the client closes, so every status stream ends with it.
    status: Mutex<Option<watch::Sender<ClientCallStatus>>>,
}

impl Default for ClientCallLease {
    fn default() -> Self {
        Self {
            next_attempt: AtomicU64::new(1),
            state: Mutex::new(LeaseState::Free),
            drain_notify: Notify::new(),
            status: Mutex::new(Some(watch::Sender::new(ClientCallStatus::default()))),
        }
    }
}

fn holder_of(state: LeaseState) -> Option<ActiveCallLease> {
    match state {
        LeaseState::Active(lease) => Some(lease),
        LeaseState::Draining { active, .. } | LeaseState::ReleasePending { active, .. } => active,
        LeaseState::Free => None,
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

    /// Watches the client's call: the latest status, after every lease transition. Once the
    /// client has closed, the receiver is already closed.
    pub(crate) fn subscribe_status(&self) -> watch::Receiver<ClientCallStatus> {
        let status = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match status.as_ref() {
            Some(sender) => sender.subscribe(),
            None => watch::channel(ClientCallStatus::default()).1,
        }
    }

    /// Closes the status watch: the client is closing.
    pub(crate) fn close_status(&self) {
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }

    /// Publishes the status after a transition; called with the state lock held, so updates
    /// can't be reordered between two transitions.
    fn publish(&self, state: LeaseState, ending: Ending) {
        let holder = holder_of(state);
        if let Some(sender) = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            sender.send_if_modified(|current| {
                let next = ClientCallStatus {
                    holder,
                    ended: match ending {
                        Ending::Keep => current.ended,
                        Ending::Clear => None,
                        Ending::Record(ended) => Some(ended),
                    },
                };
                let changed = *current != next;
                *current = next;
                changed
            });
        }
    }

    /// Whether a call may hold the devices: one is under way, or an ended one's media is still
    /// draining or overdue to release them.
    pub(crate) fn holds_devices(&self) -> bool {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        !matches!(*guard, LeaseState::Free)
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
                self.publish(*guard, Ending::Clear);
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
                self.publish(*guard, Ending::Clear);
                Ok((attempt, Some(wait_for)))
            }
        }
    }

    /// Marks an active attempt as ended, transitioning to `Draining` (if media was started) or `Free`.
    /// Records the ending (`reason`) as the client's last, unless it is a switch.
    pub(crate) fn begin_end(
        &self,
        attempt: CallAttemptId,
        needs_drain: bool,
        reason: CallEndReason,
    ) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let ended = match *guard {
            LeaseState::Active(current)
            | LeaseState::Draining {
                active: Some(current),
                ..
            }
            | LeaseState::ReleasePending {
                active: Some(current),
                ..
            } if current.attempt == attempt && reason != CallEndReason::Switched => {
                Ending::Record(CallEnding {
                    account: current.account,
                    attempt,
                    channel: current.channel,
                    reason,
                })
            }
            _ => Ending::Keep,
        };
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
            // A replacement that waited for a stuck drain ends; the stuck lease stays held.
            LeaseState::ReleasePending {
                attempt: stuck,
                active: Some(current),
            } if current.attempt == attempt => {
                *guard = LeaseState::ReleasePending {
                    attempt: stuck,
                    active: None,
                };
                false
            }
            _ => false,
        };
        self.publish(*guard, ended);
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
            LeaseState::ReleasePending {
                attempt: stuck,
                active,
            } if stuck == attempt => {
                *guard = match active {
                    Some(lease) => LeaseState::Active(lease),
                    None => LeaseState::Free,
                };
                true
            }
            _ => false,
        };
        self.publish(*guard, Ending::Keep);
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
            // A replacement waiting for this drain keeps holding the call until it ends.
            LeaseState::Draining { draining, active } if draining == attempt => {
                *guard = LeaseState::ReleasePending { attempt, active };
            }
            LeaseState::Active(current) if current.attempt == attempt => {
                *guard = LeaseState::ReleasePending {
                    attempt,
                    active: None,
                };
            }
            _ => {}
        }
        self.publish(*guard, Ending::Keep);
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
                    LeaseState::ReleasePending { attempt: stuck, .. } if stuck == attempt => {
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
    use super::{ActiveCallLease, CallEnding, ClientCallLease, ClientCallStatus};
    use crate::{AccountId, CallEndReason, ServerAddress, Uuid};

    fn account(n: u128) -> AccountId {
        let server = ServerAddress::parse("https://voice.example").unwrap().id();
        AccountId::new(server, Uuid::from_u128(n))
    }

    #[test]
    fn the_published_status_follows_every_lease_transition() {
        let lease = ClientCallLease::default();
        let status = lease.subscribe_status();
        let (alice, bob, channel) = (account(1), account(2), Uuid::from_u128(9));
        assert_eq!(*status.borrow(), ClientCallStatus::default());

        let (first, _) = lease.acquire(alice, channel, None).unwrap();
        let held = |attempt| {
            Some(ActiveCallLease {
                account: alice,
                attempt,
                channel,
            })
        };
        assert_eq!(status.borrow().holder, held(first));

        // A same-account rejoin is held at once, even while the first call drains; the first
        // call's switch is not an ending.
        let (second, wait) = lease.acquire(alice, channel, Some(first)).unwrap();
        assert_eq!(wait, Some(first));
        lease.begin_end(first, true, CallEndReason::Switched);
        assert_eq!(status.borrow().holder, held(second));
        lease.mark_drained(first);
        assert_eq!(
            *status.borrow(),
            ClientCallStatus {
                holder: held(second),
                ended: None
            }
        );

        // Another account can't take it; nothing is published for the refusal.
        assert!(lease.acquire(bob, channel, None).is_err());
        assert_eq!(status.borrow().holder, held(second));

        // Ending clears the holder while media drains and records why, and keeps it.
        lease.begin_end(second, true, CallEndReason::NegotiationFailed);
        let ended = Some(CallEnding {
            account: alice,
            attempt: second,
            channel,
            reason: CallEndReason::NegotiationFailed,
        });
        assert_eq!(
            *status.borrow(),
            ClientCallStatus {
                holder: None,
                ended
            }
        );
        lease.mark_drained(second);
        assert_eq!(
            *status.borrow(),
            ClientCallStatus {
                holder: None,
                ended
            }
        );

        // The next attempt supersedes the ending; a stuck drain is not a call either.
        let (third, _) = lease.acquire(bob, channel, None).unwrap();
        assert_eq!(status.borrow().ended, None);
        lease.begin_end(third, true, CallEndReason::LocalLeave);
        lease.mark_release_pending(third);
        assert_eq!(status.borrow().holder, None);
        assert_eq!(
            status.borrow().ended.map(|ending| ending.attempt),
            Some(third)
        );
    }

    #[test]
    fn a_switched_attempt_never_becomes_the_last_ending() {
        let lease = ClientCallLease::default();
        let status = lease.subscribe_status();
        let channel = Uuid::from_u128(9);
        let (first, _) = lease.acquire(account(1), channel, None).unwrap();
        lease.begin_end(first, false, CallEndReason::Switched);
        assert_eq!(*status.borrow(), ClientCallStatus::default());
    }

    #[test]
    fn closing_ends_every_status_stream() {
        let lease = ClientCallLease::default();
        let mut before = lease.subscribe_status();
        lease.close_status();
        let mut after = lease.subscribe_status();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        assert!(rt.block_on(before.changed()).is_err());
        assert!(rt.block_on(after.changed()).is_err());
    }

    #[test]
    fn a_replacement_failing_on_a_stuck_drain_still_leaves_its_ending() {
        let lease = ClientCallLease::default();
        let status = lease.subscribe_status();
        let (alice, channel) = (account(1), Uuid::from_u128(9));
        let (first, _) = lease.acquire(alice, channel, None).unwrap();
        // A same-account rejoin waits for the first call's media to drain.
        let (second, wait) = lease.acquire(alice, channel, Some(first)).unwrap();
        assert_eq!(wait, Some(first));
        lease.begin_end(first, true, CallEndReason::Switched);

        // The drain misses its deadline: the device lease stays held, and the waiting
        // replacement still holds the call until it fails.
        lease.mark_release_pending(first);
        assert!(lease.is_release_pending());
        assert_eq!(
            status.borrow().holder.map(|held| held.attempt),
            Some(second)
        );
        lease.begin_end(second, false, CallEndReason::ReleasePending);
        assert_eq!(
            *status.borrow(),
            ClientCallStatus {
                holder: None,
                ended: Some(CallEnding {
                    account: alice,
                    attempt: second,
                    channel,
                    reason: CallEndReason::ReleasePending,
                }),
            }
        );
        assert!(lease.is_release_pending());
        lease.mark_drained(first);
        assert!(!lease.is_release_pending());
        assert_eq!(status.borrow().holder, None);
    }

    #[test]
    fn a_late_drain_hands_the_call_to_the_waiting_replacement() {
        let lease = ClientCallLease::default();
        let (alice, channel) = (account(1), Uuid::from_u128(9));
        let (first, _) = lease.acquire(alice, channel, None).unwrap();
        let (second, _) = lease.acquire(alice, channel, Some(first)).unwrap();
        lease.mark_release_pending(first);
        lease.mark_drained(first);
        assert_eq!(lease.active().map(|held| held.attempt), Some(second));
        assert!(!lease.is_release_pending());
    }
}
