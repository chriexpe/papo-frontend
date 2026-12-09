//! Account authentication policy; typed wire calls belong to papo-api and secrets to `SecretStore`.

mod account;
pub(crate) mod admission;
mod credentials;
pub(crate) use credentials::Credentials;
mod deadline;
mod failure;
mod provisioning;
pub(crate) mod renewal;
mod restore;
mod sign_in;
pub use failure::AuthFailure;
pub(crate) use restore::restore;

use crate::{ClientError, ClientHandle, Generated, ServerAddress, Session, generation::Epoch};
use std::{
    future::Future,
    sync::{Arc, atomic::Ordering},
};
use tokio::sync::{Mutex, watch};

/// Authentication state, independent of socket connectivity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AuthState {
    /// A saved account is checking its stored credential and identity at startup.
    Restoring,
    /// A private server requires its shared password before user authentication.
    NeedsServerPassword,
    /// No usable signed-in credentials are available.
    SignedOut,
    /// An explicit authentication operation is in flight.
    SigningIn,
    /// Credentials exist but the server is unavailable for identity verification.
    NeedsServer,
    /// The account identity has been verified against the server.
    Ready,
    /// The server refused the credentials and would not renew them (revoked, banned,
    /// past the cookie's retention); explicit login is required. Routine expiry of the
    /// session token never shows here: the SDK renews it.
    Expired,
}

/// Typed authentication operations. Server bootstrap login returns an account-scoped Session.
/// Use `Session::auth` for authenticated operations; bootstrap handles never represent an account.
/// Clones serialize explicit auth mutations, not unrelated account operations.
#[derive(Clone)]
pub struct AuthService {
    pub(crate) client: ClientHandle,
    pub(crate) address: ServerAddress,
    pub(crate) session: Option<Session>,
    pub(crate) state: Arc<crate::observable::StateCell<AuthState>>,
    temporary: Arc<Mutex<Option<papo_api::RestClient>>>,
    serial: Arc<Mutex<()>>,
    /// Rotations as the running operation's cookie was admitted: which cookie a refusal
    /// refers to, so a renewal since is not repeated for it.
    presented: Arc<std::sync::atomic::AtomicU64>,
}
impl AuthService {
    pub(crate) fn for_server(client: ClientHandle, address: ServerAddress) -> Self {
        let state = crate::observable::StateCell::new(AuthState::SignedOut);
        client.inner.pool.register_auth(address.id(), &state);
        Self {
            client,
            address,
            session: None,
            state,
            temporary: Arc::new(Mutex::new(None)),
            serial: Arc::new(Mutex::new(())),
            presented: Arc::default(),
        }
    }
    pub(crate) fn for_session(session: Session) -> Self {
        Self {
            client: session.client.clone(),
            address: session.inner.address.clone(),
            state: session.inner.auth.clone(),
            session: Some(session),
            temporary: Arc::new(Mutex::new(None)),
            serial: Arc::new(Mutex::new(())),
            presented: Arc::default(),
        }
    }
    /// Subscribes to typed authentication state; intermediate states may coalesce.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<AuthState> {
        self.state.subscribe()
    }
    /// Reads the latest authentication state.
    #[must_use]
    pub fn state(&self) -> AuthState {
        *self.state.borrow()
    }

    pub(crate) async fn run<T, F, Fut>(&self, operation: F) -> Result<T, ClientError>
    where
        T: Send + 'static,
        F: FnOnce(Self, Option<Epoch>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, ClientError>> + Send + 'static,
    {
        let this = self.clone();
        let session = this.session.clone();
        let token = session.as_ref().map(|session| session.inner.tasks.token());
        self.client
            .dispatch(async move {
                let _token = token;
                this.validate(None)?;
                let _serial = this.serial.lock().await;
                if let Some(session) = session {
                    let _account_serial = session.inner.auth_serial.lock().await;
                    let epoch = session.inner.epochs.current();
                    session.inner.epochs.validate(epoch.generation)?;
                    this.presented.store(
                        session.inner.credentials.renewal.rotations(),
                        Ordering::Release,
                    );
                    let result = tokio::select! {
                        biased;
                        () = session.inner.root.cancelled() => Err(ClientError::Closed),
                        () = epoch.cancel.cancelled() => Err(ClientError::Superseded),
                        result = operation(this.clone(), Some(epoch.clone())) => result,
                    };
                    let seen = this.presented.load(Ordering::Acquire);
                    if let Err(error) = &result
                        && let Some(state) = Self::settled_failure(&session, error, seen).await
                    {
                        this.publish(Some(&epoch), state)?;
                    }
                    result
                } else {
                    operation(this.clone(), None).await
                }
            })
            .await
    }
    /// The state an account operation's failure leaves, if it changes one. A refused cookie
    /// is renewed first: only the renewal's own verdict makes the account `Expired`.
    async fn settled_failure(
        session: &Session,
        error: &ClientError,
        seen: u64,
    ) -> Option<AuthState> {
        if matches!(error, ClientError::Closed | ClientError::Superseded) {
            return None;
        }
        if !renewal::is_rejection(error) {
            return Some(Self::failure_state(error, true));
        }
        match renewal::renew(session, renewal::Trigger::Rejected { seen }).await {
            // Renewed or shared a renewal (`Ready`), the account is going away, or the
            // renewal published its own denial.
            Ok(()) | Err(ClientError::Closed | ClientError::Superseded) => None,
            Err(failure) if renewal::is_rejection(&failure) => None,
            Err(failure) => Some(Self::failure_state(&failure, true)),
        }
    }
    pub(crate) fn validate(&self, epoch: Option<&Epoch>) -> Result<(), ClientError> {
        if let (Some(session), Some(epoch)) = (&self.session, epoch) {
            session.inner.epochs.validate(epoch.generation)?;
        }
        if self.state.is_closed() || self.client.is_closed() {
            return Err(ClientError::Closed);
        }
        Ok(())
    }
    pub(crate) fn publish(
        &self,
        epoch: Option<&Epoch>,
        state: AuthState,
    ) -> Result<(), ClientError> {
        if let (Some(session), Some(epoch)) = (&self.session, epoch) {
            session.inner.epochs.apply(epoch.generation, || {
                self.state
                    .send_replace(session.inner.admitted_auth_state(state))
            })?;
        } else {
            self.validate(epoch)?;
            self.state.send_replace(state);
        }
        Ok(())
    }
    pub(crate) fn failure_state(error: &ClientError, signed_in: bool) -> AuthState {
        if let ClientError::Api(papo_api::Error::Problem { problem, .. }) = error {
            match problem.kind() {
                papo_api::ProblemKind::ServerAccessRequired => {
                    return AuthState::NeedsServerPassword;
                }
                // The backend revokes a banned user's sessions: signing in is the way back.
                papo_api::ProblemKind::Banned if signed_in => return AuthState::Expired,
                _ => {}
            }
        }
        match error {
            ClientError::Api(
                papo_api::Error::Transport
                | papo_api::Error::NotDispatched
                | papo_api::Error::Decode
                | papo_api::Error::Http {
                    status: 429 | 500..=599,
                }
                | papo_api::Error::Problem {
                    status: 429 | 500..=599,
                    ..
                },
            )
            | ClientError::Gateway(_)
            | ClientError::Timeout
            | ClientError::Secret(_) => AuthState::NeedsServer,
            ClientError::SignedOut => AuthState::SignedOut,
            ClientError::Api(
                papo_api::Error::Http { status: 401 }
                | papo_api::Error::Problem { status: 401, .. }
                | papo_api::Error::Credentials,
            )
            | ClientError::Identity
            | ClientError::InvalidAuth => {
                if signed_in {
                    AuthState::Expired
                } else {
                    AuthState::SignedOut
                }
            }
            _ => {
                if signed_in {
                    AuthState::Ready
                } else {
                    AuthState::SignedOut
                }
            }
        }
    }
    pub(crate) async fn transport(
        &self,
        epoch: Option<&Epoch>,
    ) -> Result<papo_api::RestClient, ClientError> {
        if let Some(session) = &self.session {
            // The generation's shared jar, through the same admission as every consumer.
            let current = session.inner.epochs.current();
            let rest =
                crate::scoped_request::authenticated(session, epoch.unwrap_or(&current)).await?;
            self.presented.store(
                session.inner.credentials.renewal.rotations(),
                Ordering::Release,
            );
            Ok(rest)
        } else {
            self.entry_transport().await
        }
    }
    /// Public sign-in routes share only this attempt's ephemeral server-password grant.
    /// The backend uses the same cookie name for that grant and an account credential.
    async fn entry_transport(&self) -> Result<papo_api::RestClient, ClientError> {
        if let Some(rest) = self.temporary.lock().await.take() {
            Ok(rest)
        } else {
            self.client.inner.transport(&self.address, None)
        }
    }
    pub(crate) fn generated<T>(
        &self,
        epoch: &Epoch,
        value: T,
    ) -> Result<Generated<T>, ClientError> {
        self.validate(Some(epoch))?;
        Ok(Generated {
            generation: epoch.generation,
            value,
        })
    }
}

/// Imports the account's durably fenced cookie for the first consumer of a generation.
async fn stored_transport(
    session: &Session,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<papo_api::RestClient, ClientError> {
    let secret = session
        .inner
        .credentials
        .read_secret(&session.client.inner.secrets, cancel)
        .await?
        .ok_or(ClientError::SignedOut)?;
    session
        .client
        .inner
        .transport(&session.inner.address, Some(secret.expose()))
}

/// Erases a terminal session under the same gate that admits credential rotations. The
/// driver has stopped accepting new rotations, and acquiring the gate joins any in-flight
/// write. The caller holds the registry mutation lock and checked the session incarnation.
async fn forget_credential(session: &Session) -> Result<(), ClientError> {
    let mut slot = session.inner.credentials.jar.lock().await;
    session
        .inner
        .credentials
        .delete_secret(&session.client.inner.secrets, &session.inner.root)
        .await?;
    *slot = None;
    session
        .client
        .inner
        .registry
        .set_rotation_pending(session.account(), false)
        .await?;
    Ok(())
}
