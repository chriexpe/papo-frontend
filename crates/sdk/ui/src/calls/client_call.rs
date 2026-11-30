//! The client's one call, wherever it is: on any account, while the person browses anywhere.
//!
//! A projection, not an owner. The client-wide call lease says which account and attempt hold
//! the call; that account's [`CallService`] projection says what the call is; an ended
//! attempt's own [`CallHandle`] says how it ended. Nothing here keeps call state of its own,
//! and dismissing an ending ("until you move on") is the client's.

use super::{ActiveCallView, CallService, CallSubscription};
use futures_util::{Stream, StreamExt, stream};
use papo_sdk::{
    AccountId, ActiveCallLease, CallAttemptId, CallEndReason, CallHandle, ClientHandle, Uuid,
};
use std::pin::Pin;
use tokio::sync::watch;

/// The client's call as one view.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClientCall {
    /// A call is under way (preparing, joining or connected) on this account.
    Active(ActiveCallView),
    /// The last call ended and none has started since.
    Ended(EndedCall),
}

/// How the client's last call ended, read from that attempt's own terminal snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndedCall {
    /// Account the call was on.
    pub account: AccountId,
    /// The attempt that ended; a client's dismissal of this ending is keyed by it.
    pub attempt: CallAttemptId,
    /// Voice channel the call was in, to offer joining it again.
    pub channel: Uuid,
    /// Why it ended.
    pub reason: CallEndReason,
}

/// The current view plus every later change; ends when the client closes.
pub struct ClientCallSubscription {
    /// The view when subscribing. `Ended` is only seen for endings observed after this.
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

/// The holder being followed: its projection, and its handle for reading how it ended.
struct Followed {
    attempt: CallAttemptId,
    handle: CallHandle,
    calls: CallSubscription,
}

/// What woke the projection: the lease's holder, or the followed session's own projection
/// (`None` once that session's stream ended).
enum Change {
    Holder,
    Projection(Option<super::CallView>),
}

struct Projection {
    client: ClientHandle,
    holder: watch::Receiver<Option<ActiveCallLease>>,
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
            holder: self.client.subscribe_call_owner(),
            followed: None,
            view: None,
        };
        let holder = *projection.holder.borrow_and_update();
        projection.follow(holder);
        projection.view = projection.active_view();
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
    /// Starts following `holder`'s attempt, unless it is already followed.
    fn follow(&mut self, holder: Option<ActiveCallLease>) {
        let Some(lease) = holder else {
            return;
        };
        if self
            .followed
            .as_ref()
            .is_some_and(|followed| followed.attempt == lease.attempt)
        {
            return;
        }
        let Ok(session) = self.client.session(lease.account) else {
            return;
        };
        // The lease is taken inside the coordinator's lock that `active()` also takes, so the
        // holder's attempt is visible here. Another attempt means this one already ended or was
        // replaced, and a further holder change follows; it is never a call to show.
        let Some(handle) = session
            .calls()
            .active()
            .filter(|handle| handle.attempt() == lease.attempt)
        else {
            return;
        };
        self.followed = Some(Followed {
            attempt: lease.attempt,
            handle,
            calls: CallService::new(session).subscribe(),
        });
    }

    /// The followed attempt's live view, while it is the one in its session's projection.
    fn active_view(&self) -> Option<ClientCall> {
        let followed = self.followed.as_ref()?;
        followed
            .calls
            .snapshot
            .active
            .clone()
            .filter(|active| active.attempt == followed.attempt)
            .map(ClientCall::Active)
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
            holder, followed, ..
        } = self;
        let projection_changed = async {
            match followed.as_mut() {
                Some(followed) => followed.calls.stream.next().await,
                None => std::future::pending().await,
            }
        };
        let holder_changed = holder.changed();
        let change = tokio::select! {
            changed = holder_changed => {
                changed.ok()?;
                Change::Holder
            }
            view = projection_changed => Change::Projection(view),
        };
        match change {
            Change::Holder => {
                let holder = *self.holder.borrow_and_update();
                if holder.is_none() {
                    return Some(self.ended_or_kept().await);
                }
                self.follow(holder);
            }
            // That session closed; its attempt ended with it.
            Change::Projection(None) => return Some(self.ended_or_kept().await),
            Change::Projection(Some(view)) => {
                if let Some(followed) = self.followed.as_mut() {
                    followed.calls.snapshot = view;
                }
            }
        }
        Some(self.active_view().or_else(|| self.view.clone()))
    }

    /// The view once the call is gone: the followed attempt's ending, or the current view when
    /// nothing is followed (the ending was already read from the other source, which can
    /// report the same end first).
    async fn ended_or_kept(&mut self) -> Option<ClientCall> {
        match self.followed.take() {
            Some(followed) => ended(followed).await,
            None => self.view.clone(),
        }
    }
}

/// `followed`'s ending, once its handle publishes it; `None` for a switch.
async fn ended(followed: Followed) -> Option<ClientCall> {
    let mut updates = followed.handle.subscribe();
    loop {
        let snapshot = updates.borrow_and_update().clone();
        if let Some(reason) = snapshot.end_reason() {
            // A switch is followed by the next call, never shown as an ending.
            if reason == CallEndReason::Switched {
                return None;
            }
            return Some(ClientCall::Ended(EndedCall {
                account: snapshot.account,
                attempt: snapshot.attempt,
                channel: snapshot.channel,
                reason,
            }));
        }
        // The attempt's cell closes only after publishing its ending.
        updates.changed().await.ok()?;
    }
}
