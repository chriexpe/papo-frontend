//! The client's one call, wherever it is: on any account, while the person browses anywhere.
//!
//! A projection, not an owner. The client-wide call lease publishes who holds the call and how
//! the last one ended ([`ClientCallStatus`]); the holder's account's [`CallService`] projection
//! says what a live call is. Nothing here keeps call state of its own, and dismissing an
//! ending ("until you move on") is the client's.

use super::{ActiveCallView, CallService, CallSubscription, CallView};
use futures_util::{Stream, StreamExt, stream};
use papo_sdk::{ActiveCallLease, CallAttemptId, CallEnding, ClientCallStatus, ClientHandle};
use std::pin::Pin;
use tokio::sync::watch;

/// The client's call as one view.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClientCall {
    /// A call is under way (preparing, joining or connected) on this account.
    Active(ActiveCallView),
    /// The last call ended and none has started since. A switch to another call never shows.
    Ended(CallEnding),
}

/// The current view plus every later change; ends when the client closes.
pub struct ClientCallSubscription {
    /// The view when subscribing.
    pub snapshot: Option<ClientCall>,
    /// Subsequent views; equal consecutive views are not repeated.
    pub stream: Pin<Box<dyn Stream<Item = Option<ClientCall>> + Send>>,
}

/// Observes the client's one call across every account.
///
/// A cross-account switch shows no call while the first call's media drains, then the next;
/// a switch that fails after ending the first call shows none (`switch_call`'s error says why).
#[derive(Clone)]
pub struct ClientCallService {
    client: ClientHandle,
}

/// The holder's attempt, and its account's call projection.
struct Followed {
    attempt: CallAttemptId,
    calls: CallSubscription,
}

/// What woke the projection: the lease's status, or the followed account's own projection
/// (`None` once that session's stream ended).
enum Change {
    Status,
    // Boxed: a call's view is large, the status change carries nothing.
    Projection(Option<Box<CallView>>),
}

struct Projection {
    client: ClientHandle,
    status: watch::Receiver<ClientCallStatus>,
    followed: Option<Followed>,
    view: Option<ClientCall>,
}

impl ClientCallService {
    /// Binds to `client` without starting any work.
    #[must_use]
    pub fn new(client: ClientHandle) -> Self {
        Self { client }
    }

    /// Subscribes to the client's call: which account holds it, its live view, how it ended.
    #[must_use]
    pub fn subscribe(&self) -> ClientCallSubscription {
        let mut projection = Projection {
            client: self.client.clone(),
            status: self.client.subscribe_client_call(),
            followed: None,
            view: None,
        };
        let status = *projection.status.borrow_and_update();
        projection.view = projection.apply(status);
        let snapshot = projection.view.clone();
        let changes = stream::unfold(projection, |mut projection| async move {
            let view = projection.next_view().await?;
            Some((view, projection))
        });
        ClientCallSubscription {
            snapshot,
            stream: Box::pin(changes.fuse()),
        }
    }
}

impl Projection {
    /// Follows `status`'s holder and returns the view it implies: the holder's live call once
    /// its account's projection shows that attempt, else the last ending.
    fn apply(&mut self, status: ClientCallStatus) -> Option<ClientCall> {
        let Some(lease) = status.holder else {
            self.followed = None;
            return status.ended.map(ClientCall::Ended);
        };
        self.follow(lease);
        let followed = self.followed.as_ref()?;
        followed
            .calls
            .snapshot
            .active
            .clone()
            .filter(|active| active.attempt == followed.attempt)
            .map(ClientCall::Active)
    }

    /// Starts following `lease`'s account projection, unless that attempt is followed already.
    fn follow(&mut self, lease: ActiveCallLease) {
        if self
            .followed
            .as_ref()
            .is_some_and(|followed| followed.attempt == lease.attempt)
        {
            return;
        }
        self.followed = self
            .client
            .session(lease.account)
            .ok()
            .map(|session| Followed {
                attempt: lease.attempt,
                calls: CallService::new(session).subscribe(),
            });
    }

    /// Waits for the next distinct view; `None` once the client closes.
    async fn next_view(&mut self) -> Option<Option<ClientCall>> {
        loop {
            let next = self.step().await?;
            if next != self.view {
                self.view.clone_from(&next);
                return Some(next);
            }
        }
    }

    /// One change from either source, turned into the view it implies.
    async fn step(&mut self) -> Option<Option<ClientCall>> {
        let Self {
            status, followed, ..
        } = self;
        let projection_changed = async {
            match followed.as_mut() {
                Some(followed) => followed.calls.stream.next().await,
                None => std::future::pending().await,
            }
        };
        let change = tokio::select! {
            changed = status.changed() => {
                changed.ok()?;
                Change::Status
            }
            view = projection_changed => Change::Projection(view.map(Box::new)),
        };
        match change {
            Change::Status => {}
            // That session closed; the lease's status says what became of its call.
            Change::Projection(None) => self.followed = None,
            Change::Projection(Some(view)) => {
                if let Some(followed) = self.followed.as_mut() {
                    followed.calls.snapshot = *view;
                }
            }
        }
        let status = *self.status.borrow_and_update();
        Some(self.apply(status))
    }
}
