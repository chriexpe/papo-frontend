//! The per-session task that renews the token ahead of its deadline and retries a failed
//! renewal; triggers from requests and from `AuthService` live with their callers.
//!
//! It waits on the wall clock, so a deadline that passes while the machine is suspended
//! is acted on within a minute of resuming, even without a resume hint.

use std::sync::Arc;

use super::Trigger;
use crate::{AuthState, ClientError, ClientHandle, Session, session::SessionInner};

/// Starts `session`'s schedule; it ends with the session's driver (logout, removal,
/// shutdown). The driver's start calls this once per running driver.
pub(crate) fn start(client: ClientHandle, session: Arc<SessionInner>) {
    let token = session.tasks.token();
    let runtime = client.inner.runtime.clone();
    runtime.spawn(async move {
        let _token = token;
        let cancel = session.driver_cancel.clone();
        let session = Session {
            inner: session,
            client,
        };
        tokio::select! {
            biased;
            () = cancel.cancelled() => {}
            () = run(&session) => {}
        }
    });
}

async fn run(session: &Session) {
    let renewal = &session.inner.credentials.renewal;
    let config = &session.client.inner.config;
    let mut auth = session.inner.auth.subscribe();
    let mut attempt = 0_u32;
    loop {
        // A change between reading the state and waiting is not missed: `notify_one` keeps
        // a permit for this single waiter.
        let changed = renewal.changed.notified();
        let signed_in = !matches!(
            *auth.borrow_and_update(),
            AuthState::SignedOut | AuthState::Expired
        );
        let next = renewal.next_attempt().filter(|_| signed_in);
        tokio::select! {
            biased;
            () = changed => continue,
            changed = auth.changed() => {
                if changed.is_err() {
                    return;
                }
                continue;
            }
            () = sleep_until_attempt(session, next) => {}
        }
        match super::renew(session, Trigger::Due).await {
            Ok(()) => attempt = 0,
            Err(ClientError::Closed | ClientError::Executor) => return,
            Err(_) => {
                // A transient failure: the stored cookie is kept and tried again. Within the
                // first attempts this also falls inside the backend's grace minute, should
                // the failure have hidden a rotation.
                let delay = config.backoff.delay(attempt, config.jitter.as_ref());
                attempt = attempt.saturating_add(1);
                tokio::time::sleep(delay).await;
            }
        }
    }
}

/// Waits until `next`, or forever for `None`.
async fn sleep_until_attempt(session: &Session, next: Option<std::time::SystemTime>) {
    match next {
        Some(at) => session.client.inner.config.clock.sleep_until(at).await,
        None => std::future::pending().await,
    }
}
