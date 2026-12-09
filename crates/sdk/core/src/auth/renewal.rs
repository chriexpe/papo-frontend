//! Keeps a signed-in account's session token renewed: what is known about the token in
//! use, which triggers need a rotation, and running one at a time. The rotation itself
//! is `rotation`'s; the background schedule is `schedule`'s; when the deadline falls is
//! `deadline`'s arithmetic.
//!
//! The backend's rules shape everything here. A token works for 24 hours; `/auth/refresh`
//! rotates it even when expired, and turns an already replaced token into the current one.
//! Anywhere else a replaced token is accepted for one grace minute; after that it counts
//! as a stolen cookie and every session of the user is revoked. So:
//!
//! - one cookie jar per connection generation, held by the credential owner and shared by
//!   every authenticated consumer, is rotated in place, so its clones send the new cookie;
//! - that slot's lock is the credential gate: a rotation holds it from the refresh until
//!   the new cookie is stored, so no consumer builds a jar from the replaced cookie;
//! - once its refresh is sent a rotation runs to the end (a stored cookie) whatever
//!   happens to the generation or the caller; only removal or shutdown stops it;
//! - when a refresh may have rotated without the answer arriving, the stored cookie is
//!   presented to nothing but another refresh until one is answered.

mod rotation;
pub(crate) use rotation::rotate_owner;
mod schedule;

pub(crate) use schedule::start;

use std::{sync::Mutex, time::SystemTime};

use super::deadline::{self, Deadline};
use crate::{ClientError, Session};

/// What asked for a rotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trigger {
    /// The schedule, or a consumer about to present a cookie that is expired or unsettled.
    Due,
    /// A request presenting the cookie current after `seen` rotations was refused (401).
    /// Several refused requests share one rotation: later ones find `seen` overtaken.
    Rejected { seen: u64 },
    /// `AuthService::refresh`: rotates whatever the deadline.
    Explicit,
}

/// What is known about one session's token. Lock order: the credential gate first.
#[derive(Default)]
pub(crate) struct Renewal {
    state: Mutex<State>,
    /// Wakes the schedule when the deadline or standing changes.
    pub(super) changed: tokio::sync::Notify,
}

#[derive(Default)]
struct State {
    /// The token in use's deadline; unknown for a restored opaque or legacy token.
    deadline: Option<Deadline>,
    /// When this session last rotated its token, by the wall clock.
    last_rotation: Option<SystemTime>,
    /// Rotations completed by this session.
    rotations: u64,
    standing: Standing,
}

impl State {
    /// Whether the token in use may already be refused: expired (unless just rotated, when
    /// it is the clock that disagrees), or of unknown age.
    fn unusable(&self, now: SystemTime) -> bool {
        let recently_rotated = self
            .last_rotation
            .is_some_and(|rotated_at| now < rotated_at + deadline::MIN_SPACING);
        self.deadline
            .is_none_or(|deadline| deadline.expired(now) && !recently_rotated)
    }
}

/// Whether the stored cookie can be presented as it is.
#[derive(Clone, Default)]
enum Standing {
    /// The stored cookie is the token in use.
    #[default]
    Settled,
    /// A refresh may have rotated without its answer arriving (or a previous run stopped
    /// mid-rotation): the stored cookie may be replaced and goes only to refresh.
    Uncertain,
    /// Rotated, but the secret store has not taken the new cookie yet: it is only in this
    /// transport, and the stored one is replaced.
    Unsaved(papo_api::RestClient),
    /// The server refused renewal: signing in again is the only way back. The stored
    /// cookie is never presented again: if a lost answer had hidden a rotation, it may be
    /// a replaced token, and presenting that anywhere but refresh is reuse.
    Denied(Refusal),
}

/// What the server answered when it refused renewal.
#[derive(Clone)]
pub(crate) enum Refusal {
    /// The backend's own refusal of the refresh (401, 403 `banned`).
    Refresh(papo_api::Error),
    /// The rotated cookie belongs to another user.
    Identity,
}

impl Refusal {
    fn error(&self) -> ClientError {
        match self {
            Self::Refresh(error) => ClientError::Api(error.clone()),
            Self::Identity => ClientError::Identity,
        }
    }
}

impl Renewal {
    /// Starts a restored session: its stored token's claims, and whether the last run
    /// stopped with a rotation in flight.
    pub(crate) fn restored(&self, expiry: Option<papo_api::SessionExpiry>, pending: bool) {
        let mut state = self.lock();
        state.deadline = expiry.map(Deadline::from_claims);
        if pending {
            state.standing = Standing::Uncertain;
        }
    }

    /// Starts a session that has just signed in at `now` with a token carrying `expiry`.
    pub(crate) fn signed_in(&self, expiry: Option<papo_api::SessionExpiry>, now: SystemTime) {
        self.lock().deadline =
            Some(expiry.map_or_else(|| Deadline::assumed(now), Deadline::from_claims));
    }

    /// Rotations completed so far; a caller presenting the cookie notes it beforehand.
    pub(crate) fn rotations(&self) -> u64 {
        self.lock().rotations
    }

    /// Whether the cookie must be renewed before anything presents it: expired, possibly
    /// replaced, not yet stored, or of unknown age. A token only due for renewal is still
    /// usable; the schedule renews it.
    pub(crate) fn must_renew(&self, now: SystemTime) -> bool {
        let state = self.lock();
        match state.standing {
            Standing::Uncertain | Standing::Unsaved(_) => true,
            Standing::Denied(_) => false,
            Standing::Settled => state.unusable(now),
        }
    }

    /// Whether `trigger` still needs a rotation now: another may have done its work.
    fn needed(&self, trigger: Trigger, now: SystemTime) -> bool {
        let state = self.lock();
        match (&state.standing, trigger) {
            (Standing::Denied(_), Trigger::Due | Trigger::Rejected { .. }) => false,
            // Asked for explicitly, or the stored cookie is unsettled.
            (_, Trigger::Explicit) | (Standing::Uncertain | Standing::Unsaved(_), _) => true,
            (Standing::Settled, Trigger::Rejected { seen }) => state.rotations == seen,
            // Whatever admission must renew, the schedule's next renewal included.
            (Standing::Settled, Trigger::Due) => {
                state.unusable(now)
                    || state.deadline.is_some_and(|deadline| {
                        now >= deadline::next_renewal(deadline, state.last_rotation)
                    })
            }
        }
    }

    /// When the schedule should next try: `None` waits for a change.
    fn next_attempt(&self) -> Option<SystemTime> {
        let state = self.lock();
        match state.standing {
            Standing::Denied(_) => None,
            Standing::Uncertain | Standing::Unsaved(_) => Some(SystemTime::UNIX_EPOCH),
            Standing::Settled => Some(state.deadline.map_or(SystemTime::UNIX_EPOCH, |deadline| {
                deadline::next_renewal(deadline, state.last_rotation)
            })),
        }
    }

    /// The server's refusal of renewal, if it refused: admission answers with it instead of
    /// presenting the stored cookie.
    pub(crate) fn refusal(&self) -> Option<ClientError> {
        match &self.lock().standing {
            Standing::Denied(refusal) => Some(refusal.error()),
            _ => None,
        }
    }

    /// The transport holding a rotated cookie the store has not taken yet.
    pub(crate) fn unsaved(&self) -> Option<papo_api::RestClient> {
        match &self.lock().standing {
            Standing::Unsaved(rest) => Some(rest.clone()),
            _ => None,
        }
    }

    fn rotated(&self, deadline: Deadline, now: SystemTime) {
        let mut state = self.lock();
        state.deadline = Some(deadline);
        state.last_rotation = Some(now);
        state.rotations = state.rotations.saturating_add(1);
        state.standing = Standing::Settled;
        drop(state);
        self.changed.notify_one();
    }

    fn set_standing(&self, standing: Standing) {
        self.lock().standing = standing;
        self.changed.notify_one();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Whether `error` is the server refusing the presented cookie (401), which a renewal may
/// cure, rather than a verdict on the account. A private server asking for its own password
/// also answers 401; renewing does not cure that.
pub(crate) fn is_rejection(error: &ClientError) -> bool {
    match error {
        ClientError::Api(papo_api::Error::Http { status: 401 }) => true,
        ClientError::Api(papo_api::Error::Problem {
            status: 401,
            problem,
        }) => problem.kind() != papo_api::ProblemKind::ServerAccessRequired,
        _ => false,
    }
}

/// Has every refusal of `rest`'s current cookie, by any consumer holding a clone, start a
/// shared renewal in the background. The refused request is not sent again: its caller
/// keeps its result, and later requests get the renewed cookie, or the account `Expired`.
pub(crate) fn report_refusals(session: &Session, rest: &papo_api::RestClient) {
    // Weak: the jar lives in the session it reports to.
    let inner = std::sync::Arc::downgrade(&session.inner);
    let client = std::sync::Arc::downgrade(&session.client.inner);
    rest.observe_refusals(move || {
        let (Some(inner), Some(client)) = (inner.upgrade(), client.upgrade()) else {
            return;
        };
        if inner.driver_cancel.is_cancelled() {
            return;
        }
        let seen = inner.credentials.renewal.rotations();
        let task = inner.tasks.token();
        let runtime = client.runtime.clone();
        let session = Session {
            inner,
            client: crate::ClientHandle { inner: client },
        };
        runtime.spawn(async move {
            let _task = task;
            // Its verdict is published by the renewal itself.
            let _ = renew(&session, Trigger::Rejected { seen }).await;
        });
    });
}

/// Renews `session`'s token if `trigger` still needs it, sharing the work with concurrent
/// triggers. Runs as its own task: a caller that stops waiting (a superseded generation, a
/// dropped future) never abandons a refresh between sending it and storing its cookie.
/// # Errors
/// Returns `Closed` after logout, removal or shutdown, the refusal when the server denies
/// renewal (the account is then `Expired`), or a transient failure; the stored cookie is
/// never lost on a transient failure.
pub(crate) async fn renew(session: &Session, trigger: Trigger) -> Result<(), ClientError> {
    let task = session.inner.tasks.token();
    let session = session.clone();
    session
        .client
        .inner
        .runtime
        .clone()
        .spawn(async move {
            let _task = task;
            rotation::rotate(&session, trigger).await
        })
        .await
        .map_err(|_| ClientError::Executor)?
}

#[cfg(test)]
mod tests;
