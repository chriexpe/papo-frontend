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
/// itself starts again only when the registry or sessions change, so one that cannot
/// subscribe never spins.
pub(crate) async fn run<Task>(
    client: ClientHandle,
    mut start: impl FnMut(Session) -> Task,
    mut closed: impl FnMut(AccountId),
) where
    Task: Future<Output = ()> + Send + 'static,
{
    let mut registry = client.subscribe_registry();
    let mut sessions = client.subscribe_session_changes();
    let mut tasks = JoinSet::new();
    let mut running: HashMap<AccountId, (Session, AbortHandle)> = HashMap::new();
    loop {
        sessions.borrow_and_update();
        // Login may publish its session before its saved registry row. Observe both, so
        // either publication order starts the worker for a new or re-added account.
        let snapshot = Arc::clone(&registry.borrow_and_update());
        running.retain(|account, (owner, task)| {
            if owner.is_closed() || client.session(*account).is_err() {
                task.abort();
                closed(*account);
                return false;
            }
            !task.is_finished()
        });
        for account in &snapshot.accounts {
            if let Entry::Vacant(slot) = running.entry(account.id)
                && let Ok(session) = client.session(account.id)
            {
                let task = tasks.spawn(start(session.clone()));
                slot.insert((session, task));
            }
        }
        loop {
            tokio::select! {
                changed = registry.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    break;
                }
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

/// A projection's watches on each shown account. The receiver's current value can be read on
/// every projection pass. The change task starts once, before that first read, and is aborted
/// along with its siblings when the account is hidden or its session is replaced.
pub(crate) struct AccountWatches<T> {
    entries: HashMap<AccountId, (T, JoinSet<()>)>,
    wake: tokio::sync::watch::Sender<()>,
}

impl<T> AccountWatches<T> {
    pub(crate) fn new() -> (Self, tokio::sync::watch::Receiver<()>) {
        let (wake, changes) = tokio::sync::watch::channel(());
        (
            Self {
                entries: HashMap::new(),
                wake,
            },
            changes,
        )
    }

    pub(crate) fn get(
        &mut self,
        account: AccountId,
        current: impl FnOnce(&T) -> bool,
        subscribe: impl FnOnce(&mut JoinSet<()>, &tokio::sync::watch::Sender<()>) -> T,
    ) -> &T {
        if self
            .entries
            .get(&account)
            .is_some_and(|(old, _)| !current(old))
        {
            self.entries.remove(&account);
        }
        &self
            .entries
            .entry(account)
            .or_insert_with(|| {
                let mut tasks = JoinSet::new();
                let current = subscribe(&mut tasks, &self.wake);
                (current, tasks)
            })
            .0
    }

    pub(crate) fn retain(&mut self, keep: impl Fn(AccountId) -> bool) {
        self.entries.retain(|account, _| keep(*account));
    }
}

/// Keeps the sender's current value available and wakes the projection when it changes.
pub(crate) fn wake_on_change<T: Clone + Send + Sync + 'static>(
    mut current: tokio::sync::watch::Receiver<T>,
    tasks: &mut JoinSet<()>,
    wake: &tokio::sync::watch::Sender<()>,
) -> tokio::sync::watch::Receiver<T> {
    let result = current.clone();
    let wake = wake.clone();
    tasks.spawn(async move {
        while current.changed().await.is_ok() {
            wake.send_replace(());
        }
    });
    result
}
