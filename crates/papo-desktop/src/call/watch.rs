//! The watches behind the shell's call state: the client's one call (`ClientCallService`) and,
//! for each open account session, its rooms and voice access (`CallService`). Each posts every
//! view it sees to the UI thread; the projections, their coalescing and the call itself are the
//! SDK's.

use futures_util::StreamExt;
use papo_sdk::{AccountId, ClientHandle, Session};
use papo_sdk_ui::{CallService, CallView, ClientCall, ClientCallService};
use rune::Tx;

use crate::sdk_bridge::Updates;

/// Applies the client's call on the UI thread; returns whether the view changed.
pub(crate) type ApplyClient<S> = fn(&mut S, Option<ClientCall>, &mut Tx) -> bool;

/// Applies an account's rooms (`None` once its session closed); returns whether the view
/// changed.
pub(crate) type ApplyAccount<S> = fn(&mut S, AccountId, Option<CallView>, &mut Tx) -> bool;

/// Posts the client's call, now and at each change, until the client closes.
pub(crate) async fn client_call<S: 'static>(
    client: ClientHandle,
    updates: Updates<S>,
    apply: ApplyClient<S>,
) {
    let subscription = ClientCallService::new(client).subscribe();
    let snapshot = subscription.snapshot;
    updates.send_tx(move |state, tx| apply(state, snapshot, tx));
    let mut stream = subscription.stream;
    while let Some(view) = stream.next().await {
        updates.send_tx(move |state, tx| apply(state, view, tx));
    }
}

/// Posts each open account's rooms and voice access, now and at each change, until the client
/// closes; one watch per session (`session_tasks`), and `None` when a session closes.
pub(crate) async fn accounts<S: 'static>(
    client: ClientHandle,
    updates: Updates<S>,
    apply: ApplyAccount<S>,
) {
    let closed = updates.clone();
    let registry = client.clone();
    crate::session_tasks::run(
        client,
        |session| account(session, updates.clone(), apply),
        move |account| {
            let registry = registry.clone();
            closed.send_tx(move |state, tx| {
                registry.session(account).is_err() && apply(state, account, None, tx)
            });
        },
    )
    .await;
}

/// One account's rooms, until its session closes.
async fn account<S: 'static>(session: Session, updates: Updates<S>, apply: ApplyAccount<S>) {
    let account = session.account();
    let post = |view| {
        let owner = session.clone();
        updates
            .send_tx(move |state, tx| !owner.is_closed() && apply(state, account, Some(view), tx));
    };
    let subscription = CallService::new(session.clone()).subscribe();
    let snapshot = subscription.snapshot;
    post(snapshot);
    let mut stream = subscription.stream;
    while let Some(view) = stream.next().await {
        post(view);
    }
}
