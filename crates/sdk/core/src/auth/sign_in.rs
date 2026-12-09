//! Sign-in attempts and verified account replacement; storage alone allocates credential generations.

use crate::{
    AccountId, AuthService, AuthState, ClientError, Generation, Session, UnixMicros,
    secret::{SecretKey, SecretValue},
    session::SessionInner,
};
use papo_api::{
    RestClient,
    wire::{
        GenericResponse, LoginRequest, LoginServerRequest, PasswordResetConsumeRequest,
        RegisterRequest, RegisterResponse, WhoamiResponse,
    },
};
use std::sync::Arc;

impl AuthService {
    /// Registers through the typed backend route; registration does not sign in.
    /// # Errors
    /// Returns closed, transport, backend, timeout or decoding failures.
    pub async fn register(
        &self,
        request: RegisterRequest,
    ) -> Result<RegisterResponse, ClientError> {
        self.run(move |this, epoch| async move {
            let rest = this.entry_transport().await?;
            let result = this.client.inner.request(rest.register(&request)).await;
            this.validate(epoch.as_ref())?;
            *this.temporary.lock().await = Some(rest);
            if let Err(error) = &result {
                this.publish(
                    epoch.as_ref(),
                    Self::failure_state(error, this.session.is_some()),
                )?;
            }
            result
        })
        .await
    }
    /// Acquires private-server access before login; passwords are never written to SDK files.
    /// # Errors
    /// Returns typed backend, generation or credential persistence failures.
    pub async fn server_login(&self, request: LoginServerRequest) -> Result<(), ClientError> {
        self.run(move |this, epoch| async move {
            let rest = this.entry_transport().await?;
            let result = this.client.inner.request(rest.login_server(&request)).await;
            this.validate(epoch.as_ref())?;
            if let Err(error) = result {
                this.publish(
                    epoch.as_ref(),
                    Self::failure_state(&error, this.session.is_some()),
                )?;
                return Err(error);
            }
            *this.temporary.lock().await = Some(rest);
            if this.session.is_none() {
                this.publish(epoch.as_ref(), AuthState::SignedOut)?;
            }
            Ok(())
        })
        .await
    }
    /// Signs in, verifies whoami, persists credentials, and replaces only that account's session.
    /// Every earlier handle to a replaced account is revoked before the new one is returned.
    /// # Errors
    /// Returns typed backend failures, identity mismatch, storage or credential uncertainty.
    pub async fn login(
        &self,
        request: LoginRequest,
        created_at: UnixMicros,
    ) -> Result<Session, ClientError> {
        self.login_with_selection(request, created_at, true).await
    }

    /// Signs in while preserving the server's existing account selection. A first account
    /// becomes active. Callers can select the returned session if the original UI request
    /// still applies when verification completes.
    /// # Errors
    /// Returns the same authentication and storage failures as [`Self::login`].
    pub async fn login_preserving_active_account(
        &self,
        request: LoginRequest,
        created_at: UnixMicros,
    ) -> Result<Session, ClientError> {
        self.login_with_selection(request, created_at, false).await
    }

    async fn login_with_selection(
        &self,
        request: LoginRequest,
        created_at: UnixMicros,
        activate_new: bool,
    ) -> Result<Session, ClientError> {
        let previous = self.state.send_replace(AuthState::SigningIn);
        let _attempt = SignInState {
            state: self.state.clone(),
            previous,
        };
        let admitted = self.client.inner.pool.admit_login();
        let verified = self
            .run(move |this, epoch| async move {
                let rest = this.entry_transport().await?;
                let result = async {
                    this.client.inner.request(rest.login(&request)).await?;
                    let identity = this.client.inner.request(rest.whoami()).await?;
                    this.validate(epoch.as_ref())?;
                    let user = identity
                        .id
                        .as_deref()
                        .and_then(|id| id.parse().ok())
                        .ok_or(ClientError::InvalidAuth)?;
                    if identity.username.as_deref().is_none_or(str::is_empty) {
                        return Err(ClientError::InvalidAuth);
                    }
                    let account = AccountId::new(this.address.id(), user);
                    if this
                        .session
                        .as_ref()
                        .is_some_and(|session| session.account() != account)
                    {
                        return Err(ClientError::Identity);
                    }
                    Ok((identity, account))
                }
                .await;
                match result {
                    Ok((identity, account)) => Ok(VerifiedLogin {
                        rest,
                        identity,
                        account,
                        generation: epoch.map(|epoch| epoch.generation),
                        admitted,
                    }),
                    Err(error) => {
                        this.publish(
                            epoch.as_ref(),
                            Self::failure_state(&error, this.session.is_some()),
                        )?;
                        *this.temporary.lock().await = Some(rest);
                        Err(error)
                    }
                }
            })
            .await?;
        let this = self.clone();
        let client = self.client.clone();
        self.client
            .dispatch(
                async move { install(&client, &this, verified, created_at, activate_new).await },
            )
            .await
    }
    /// Consumes an explicitly supplied reset link through the typed API.
    /// # Errors
    /// Returns backend reset-link rejection, timeout, closed or stale-generation failures.
    pub async fn password_reset(
        &self,
        request: PasswordResetConsumeRequest,
    ) -> Result<GenericResponse, ClientError> {
        self.run(move |this, epoch| async move {
            let rest = this.entry_transport().await?;
            let result = this
                .client
                .inner
                .request(rest.password_reset(&request))
                .await;
            this.validate(epoch.as_ref())?;
            *this.temporary.lock().await = Some(rest);
            result
        })
        .await
    }
}

struct VerifiedLogin {
    rest: RestClient,
    identity: WhoamiResponse,
    account: AccountId,
    generation: Option<Generation>,
    admitted: u64,
}

async fn install(
    client: &crate::ClientHandle,
    auth: &AuthService,
    verified: VerifiedLogin,
    created_at: UnixMicros,
    activate_new: bool,
) -> Result<Session, ClientError> {
    let guard = client.inner.mutation.lock().await;
    if let Some(job_id) = client
        .inner
        .registry
        .removal_job_id(verified.account)
        .await?
    {
        return Err(ClientError::RemovalPending { job_id });
    }
    if let (Some(session), Some(generation)) = (&auth.session, verified.generation) {
        session.inner.epochs.validate(generation)?;
    }
    if !client
        .inner
        .pool
        .login_is_current(verified.account, verified.admitted)
    {
        return Err(ClientError::Superseded);
    }
    // Recheck visibility under the same serialization as removal; a late login cannot resurrect it.
    if !client
        .inner
        .registry
        .servers()
        .await?
        .iter()
        .any(|server| server.address.id() == verified.account.server())
    {
        return Err(ClientError::NotFound);
    }
    let generation = save_account(client, &verified, created_at, activate_new).await?;
    client.inner.pool.stop(verified.account).await;
    client
        .inner
        .secrets
        .activate(verified.account, generation)?;
    let inner = SessionInner::new_with_calls(
        verified.account,
        auth.address.clone(),
        SecretKey::new(verified.account, generation),
        Arc::clone(&client.inner.pool.next),
        client.inner.pool.root.child_token(),
        AuthState::SigningIn,
        client.inner.config.call,
        Arc::clone(&client.inner.call_lease),
    );
    let epoch = inner.epochs.current();
    let _task = inner.tasks.token();
    // An account may be obtained as soon as its shell enters the pool. Admission, rotation
    // and logout must wait until this incarnation has finished installing its credential.
    let credential = inner.credentials.jar.lock().await;
    crate::reading::catch_up_sync::hydrate_from_storage(client, &inner).await?;
    client.inner.pool.insert(Arc::clone(&inner)).await;
    client.inner.publish_registry().await?;
    drop(guard);
    let snapshot = verified.rest.credential_snapshot()?;
    let result = inner
        .credentials
        .write_secret(
            &client.inner.secrets,
            SecretValue::new(snapshot.expose_bytes().to_vec()),
            &epoch.cancel,
        )
        .await;
    if let Err(error) = result {
        inner.auth.send_replace(AuthState::Expired);
        return Err(error);
    }
    // A fresh sign-in replaced whatever a rotation in flight had left stored.
    client
        .inner
        .registry
        .set_rotation_pending(verified.account, false)
        .await?;
    inner.credentials.renewal.signed_in(
        verified.rest.session_expiry(),
        client.inner.config.clock.now(),
    );
    inner.epochs.apply(epoch.generation, || {
        client.inner.pool.admit_private(&inner);
        inner.auth.send_replace(AuthState::Ready)
    })?;
    drop(credential);
    auth.state.send_replace(AuthState::Ready);
    crate::connection_driver::start(client.clone(), Arc::clone(&inner));
    Ok(Session {
        inner,
        client: client.clone(),
    })
}

/// Saves the signed-in account with the names whoami reported, allocating its credential
/// generation when the account is new. Every sign-in refreshes the names, so a rename on
/// the server reaches a saved account.
async fn save_account(
    client: &crate::ClientHandle,
    verified: &VerifiedLogin,
    created_at: UnixMicros,
    activate_new: bool,
) -> Result<crate::secret::CredentialGeneration, ClientError> {
    let registry = &client.inner.registry;
    let accounts = registry.accounts(verified.account.server()).await?;
    let active = activate_new || accounts.is_empty();
    let saved = accounts
        .into_iter()
        .find(|account| account.id == verified.account);
    // `login` rejected a whoami without a username before getting here.
    let username = verified
        .identity
        .username
        .clone()
        .ok_or(ClientError::InvalidAuth)?;
    let display_name = verified
        .identity
        .nickname
        .clone()
        .filter(|nickname| crate::nickname::is_stated(nickname))
        .or_else(|| Some(username.clone()));
    if let Some(saved) = saved {
        registry
            .update_account_names(verified.account, username, display_name)
            .await?;
        return Ok(saved.credential_generation);
    }
    Ok(registry
        .add_account(
            verified.account,
            username,
            display_name,
            None,
            active,
            created_at,
        )
        .await?)
}

/// A canceled/failed attempt cannot strand observers in `SigningIn`.
struct SignInState {
    state: Arc<crate::observable::StateCell<AuthState>>,
    previous: AuthState,
}
impl Drop for SignInState {
    fn drop(&mut self) {
        self.state.send_if_modified(|state| {
            if *state != AuthState::SigningIn {
                return false;
            }
            *state = if self.previous == AuthState::SigningIn {
                AuthState::SignedOut
            } else {
                self.previous
            };
            true
        });
    }
}
