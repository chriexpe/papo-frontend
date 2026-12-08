//! Generation-fenced reconnect task; transport connects once and resource reconciliation owns its journal.

use crate::{
    AuthState, ClientError, ClientHandle, ConnectionState, Generated, generation::Epoch,
    session::SessionInner,
};
use papo_api::gateway::{Event, Gateway};
use std::{future::Future, pin::Pin, sync::Arc};

mod api_connector;

use api_connector::ApiConnector;
#[cfg(test)]
use api_connector::publish_round_trip;

type IoFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, ClientError>> + Send + 'a>>;
pub(crate) trait Socket: Send {
    fn next(&mut self) -> IoFuture<'_, Option<Event>>;
    fn resources(&self) -> Option<crate::reconcile::ResourceConnection> {
        None
    }
}
impl Socket for Gateway {
    fn next(&mut self) -> IoFuture<'_, Option<Event>> {
        Box::pin(async { Ok(Gateway::next(self).await?) })
    }
}
type Recovery<'a> = Pin<Box<dyn Future<Output = Option<ClientError>> + Send + 'a>>;
pub(crate) trait Connector: Send + Sync {
    fn connect<'a>(
        &'a self,
        session: &'a Arc<SessionInner>,
        epoch: &'a Epoch,
    ) -> IoFuture<'a, Box<dyn Socket>>;
    /// Renews after the server refused the cookie a connected socket's requests carried,
    /// `seen` rotations in. `None` when renewed; otherwise the failure that stands.
    fn recover<'a>(
        &'a self,
        _session: &'a Arc<SessionInner>,
        _seen: u64,
        refusal: ClientError,
    ) -> Recovery<'a> {
        Box::pin(std::future::ready(Some(refusal)))
    }
}
pub(crate) fn start(client: ClientHandle, session: Arc<SessionInner>) {
    if session
        .private_ready
        .load(std::sync::atomic::Ordering::Acquire)
    {
        crate::outgoing::dispatch::start(crate::Session {
            inner: Arc::clone(&session),
            client: client.clone(),
        });
    }
    if session
        .driver_running
        .swap(true, std::sync::atomic::Ordering::AcqRel)
    {
        return;
    }
    let expiry_session = Arc::clone(&session);
    let expiry_token = session.tasks.token();
    client.inner.runtime.spawn(async move {
        let _token = expiry_token;
        crate::activity::expire_loop(expiry_session).await;
    });
    crate::auth::renewal::start(client.clone(), Arc::clone(&session));
    let token = session.tasks.token();
    let runtime = client.inner.runtime.clone();
    runtime.spawn(async move {
        let _token = token;
        drive(
            &client.inner.config,
            &session,
            &ApiConnector(client.clone()),
        )
        .await;
        session
            .driver_running
            .store(false, std::sync::atomic::Ordering::Release);
    });
}

pub(crate) async fn drive(
    config: &crate::ClientConfig,
    session: &Arc<SessionInner>,
    connector: &dyn Connector,
) {
    let mut attempt = 0_u32;
    loop {
        if session.root.is_cancelled() || session.driver_cancel.is_cancelled() {
            return;
        }
        let epoch = session.epochs.current();
        if session
            .history
            .generation_changed(epoch.generation)
            .await
            .is_err()
        {
            continue;
        }
        if session
            .status(epoch.generation, ConnectionState::Connecting)
            .is_err()
        {
            continue;
        }
        let connected = tokio::select! {
            biased;
            () = session.root.cancelled() => return,
            () = session.driver_cancel.cancelled() => return,
            () = epoch.cancel.cancelled() => continue,
            result = connector.connect(session, &epoch) => result,
        };
        // Rotations as the connection's cookie was admitted, once it was.
        let mut admitted_at = None;
        let failure = match connected {
            Ok(mut socket) => {
                admitted_at = Some(session.credentials.renewal.rotations());
                let reconciles = socket.resources().is_some();
                if !reconciles
                    && session
                        .status(epoch.generation, ConnectionState::Online)
                        .is_err()
                {
                    continue;
                }
                let _ = session.epochs.apply(epoch.generation, || {
                    session.auth.send_replace(AuthState::Ready)
                });
                if !reconciles {
                    attempt = 0;
                }
                let mut recovery = session.resource_recovery.subscribe();
                let failure = tokio::select! {
                    biased;
                    () = session.driver_cancel.cancelled() => return,
                    _ = recovery.wait_for(|requested| *requested == Some(epoch.generation)) => Some(ClientError::ReconcileRequired),
                    result = pump(session, &epoch, socket.as_mut()) => result,
                };
                // A reconciling socket proves the connection only once reconcile reaches
                // Online. A reply rejected before that keeps growing the delay, so a
                // persistently malformed backend never retries at the initial interval.
                if reconciles && reached_online(session, epoch.generation) {
                    attempt = 0;
                }
                failure
            }
            Err(error) => Some(error),
        };
        let Some(error) = failure else {
            continue;
        };
        if session.epochs.validate(epoch.generation).is_err() {
            continue;
        }
        let Some(error) = unless_renewed(connector, session, admitted_at, error).await else {
            if !wait_backoff(config, session, epoch.generation, &mut attempt).await {
                return;
            }
            continue;
        };
        let auth_state =
            session.admitted_auth_state(crate::AuthService::failure_state(&error, true));
        if session
            .epochs
            .apply(epoch.generation, || session.auth.send_replace(auth_state))
            .is_err()
        {
            continue;
        }
        if matches!(error, ClientError::Identity | ClientError::SignedOut)
            || auth_state == AuthState::Expired
        {
            let _ = session.status(epoch.generation, ConnectionState::Offline);
            tokio::select! {
                biased;
                () = session.root.cancelled() => return,
                () = session.driver_cancel.cancelled() => return,
                () = epoch.cancel.cancelled() => continue,
            }
        }
        if !wait_backoff(config, session, epoch.generation, &mut attempt).await {
            return;
        }
    }
}

/// A refusal on a live connection (its admission already renewed for its own refusals) may
/// only need renewing, say with a clock behind the server's: not `Expired` yet. `None`
/// when renewed; otherwise the failure that stands.
async fn unless_renewed(
    connector: &dyn Connector,
    session: &Arc<SessionInner>,
    admitted_at: Option<u64>,
    error: ClientError,
) -> Option<ClientError> {
    match admitted_at {
        Some(seen) if crate::auth::renewal::is_rejection(&error) => {
            connector.recover(session, seen, error).await
        }
        _ => Some(error),
    }
}

/// Between the driver's `Connecting` and its next status, only reconcile writes one
/// (session stop also does, but then the driver exits). So after the pump returns, the
/// status still shows whether this generation got as far as Online.
fn reached_online(session: &SessionInner, generation: crate::Generation) -> bool {
    *session.connection.borrow()
        == crate::ConnectionStatus {
            generation,
            state: ConnectionState::Online,
        }
}

async fn wait_backoff(
    config: &crate::ClientConfig,
    session: &SessionInner,
    failed: crate::Generation,
    attempt: &mut u32,
) -> bool {
    let next = match session.epochs.replace(Some(failed), |_| {}) {
        Ok(next) => next,
        Err(ClientError::Superseded) => return true,
        Err(_) => return false,
    };
    if session
        .history
        .generation_changed(next.generation)
        .await
        .is_err()
    {
        return true;
    }
    let retry_at =
        tokio::time::Instant::now() + config.backoff.delay(*attempt, config.jitter.as_ref());
    *attempt = attempt.saturating_add(1);
    if session
        .status(next.generation, ConnectionState::Backoff { retry_at })
        .is_err()
    {
        return true;
    }
    tokio::select! {
        biased;
        () = session.root.cancelled() => false,
        () = session.driver_cancel.cancelled() => false,
        () = next.cancel.cancelled() => true,
        () = tokio::time::sleep_until(retry_at) => true,
    }
}

#[cfg(test)]
mod tests;

/// Whether a reconcile failure means the account cache itself cannot be trusted. Only
/// storage-level faults do; a history layout invariant (`HistoryLayout`) is rejected before
/// any write, so it leaves the cache intact and never discards it.
fn invalidates_account_cache(
    session: &SessionInner,
    generation: crate::Generation,
    error: &ClientError,
) -> bool {
    // A failed resource commit may already have switched SQLite's visible revision.
    // Its replacement must reload that revision even when downstream installation hit I/O.
    if *session.resource_recovery.borrow() == Some(generation) {
        return false;
    }
    matches!(
        error,
        ClientError::Cache(
            crate::CacheError::Storage(_)
                | crate::CacheError::InvalidData
                | crate::CacheError::TaskStopped
        )
    )
}

/// A pin callback and the socket share one discard decision. Wait for any admitted
/// writer to finish: a failed cleanup can stop SQLite before the writer marks its
/// switched revision recoverable. A newer cache instance must survive a late callback.
pub(crate) async fn discard_failed_cache(
    session: &SessionInner,
    client: &crate::ClientHandle,
    cache: &Arc<crate::AccountCache>,
    generation: crate::Generation,
    error: &ClientError,
) -> Result<(), ClientError> {
    if invalidates_account_cache(session, generation, error) {
        let _guard = crate::resource_commit::reserve(session).await;
        session.epochs.validate(generation)?;
        if invalidates_account_cache(session, generation, error) {
            client.inner.caches.invalidate_current(cache).await?;
        }
    }
    Ok(())
}

/// Serves exactly one socket; returning a failure never reconnects inside the API layer.
async fn pump(
    session: &Arc<SessionInner>,
    epoch: &Epoch,
    socket: &mut dyn Socket,
) -> Option<ClientError> {
    if let Some(resources) = socket.resources() {
        let result = crate::reconcile::run(session, epoch, socket, &resources).await;
        if let Err(error) = &result
            && let Err(failure) = discard_failed_cache(
                session,
                &resources.client,
                &resources.cache,
                epoch.generation,
                error,
            )
            .await
        {
            return Some(failure);
        }
        return result.err();
    }
    loop {
        let next = tokio::select! {
            biased;
            () = session.root.cancelled() => return None,
            () = epoch.cancel.cancelled() => return None,
            result = socket.next() => result,
        };
        match next {
            Ok(Some(event)) => {
                let closed = matches!(event, Event::Closed(_));
                crate::calls::receive_gateway_event(
                    session,
                    epoch.generation,
                    &event,
                    &tokio::runtime::Handle::current(),
                );
                if !crate::calls::is_voice_only_event(&event) {
                    let _ = session.epochs.apply(epoch.generation, || {
                        session.events.send(Generated {
                            generation: epoch.generation,
                            value: event,
                        })
                    });
                }
                if closed {
                    return Some(ClientError::Gateway(papo_api::gateway::Error::Transport));
                }
            }
            Ok(None) => {
                return Some(ClientError::Gateway(papo_api::gateway::Error::Transport));
            }
            Err(error) => return Some(error),
        }
    }
}
