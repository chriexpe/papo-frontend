//! One task per open account session, started as sessions open and dropped
//! as they close: what each watch over every signed-in account (live state,
//! notifications) runs on.
//!
//! Owns only the loop. What each task does, and what the shell hears when a
//! session closes, are its caller's.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use papo_sdk::{AccountId, ClientHandle, Session};
use tokio::task::{AbortHandle, JoinSet};

/// Runs until the client closes: `start` for each open session, its task
/// aborted (and `closed` called) when the session goes. A task that ended by
/// itself starts again only when the sessions change, so one that cannot
/// subscribe never spins.
pub(crate) async fn run<Task>(
    client: ClientHandle,
    mut start: impl FnMut(Session) -> Task,
    mut closed: impl FnMut(AccountId),
) where
    Task: Future<Output = ()> + Send + 'static,
{
    let mut sessions = client.subscribe_session_changes();
    let mut tasks = JoinSet::new();
    let mut running: HashMap<AccountId, AbortHandle> = HashMap::new();
    loop {
        sessions.borrow_and_update();
        let registry = Arc::clone(&client.subscribe_registry().borrow());
        let open: Vec<Session> = registry
            .accounts
            .iter()
            .filter_map(|account| client.session(account.id).ok())
            .collect();
        running.retain(|account, task| {
            let kept = open.iter().any(|session| session.account() == *account);
            if !kept {
                task.abort();
                closed(*account);
            }
            kept && !task.is_finished()
        });
        for session in open {
            if let Entry::Vacant(slot) = running.entry(session.account()) {
                slot.insert(tasks.spawn(start(session)));
            }
        }
        loop {
            tokio::select! {
                changed = sessions.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    break;
                }
                // Reaped, not restarted: see above.
                Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
            }
        }
    }
}
