//! Asynchronous client entry points and committed registry notifications; UI projections live above them.

use crate::{
    AccountId, AuthService, ClientError, SavedAccount, SavedServer, ServerAddress, ServerId,
    Session, UnixMicros, client::ClientInner, removal::RemovalJob,
};
use crate::{AddedServer, ServerDiscovery};
use std::{future::Future, sync::Arc};
use tokio::sync::watch;

/// A coherent non-secret durable registry image, not a view-shaped UI list.
#[derive(Clone, Default)]
pub struct RegistrySnapshot {
    /// Monotonically increasing publication version within this Client.
    pub version: u64,
    /// Visible servers in durable order.
    pub servers: Vec<SavedServer>,
    /// Visible account metadata, grouped in server order.
    pub accounts: Vec<SavedAccount>,
    /// Hidden removals and their typed retry failures.
    pub removals: Vec<RemovalJob>,
}

/// Cloneable service access, without ownership of runtime shutdown.
#[derive(Clone)]
pub struct ClientHandle {
    pub(crate) inner: Arc<ClientInner>,
}
impl ClientHandle {
    /// True after work admission closes.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.inner.pool.root.is_cancelled()
    }
    /// Atomic baseline plus a bounded/coalescing committed registry notification stream.
    #[must_use]
    pub fn subscribe_registry(&self) -> watch::Receiver<Arc<RegistrySnapshot>> {
        self.inner.registry_rx.clone()
    }
    /// Subscribes before looking up account sessions to observe insertion, private admission,
    /// replacement and closure.
    ///
    /// This bounded wakeup carries no authority or identity. After each change, resolve the
    /// required exact account through `session`; intermediate lifecycle changes may coalesce.
    #[must_use]
    pub fn subscribe_session_changes(&self) -> watch::Receiver<()> {
        self.inner.pool.subscribe_changes()
    }
    pub(crate) async fn dispatch<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T, ClientError>> + Send + 'static,
    ) -> Result<T, ClientError> {
        let token = self.inner.tasks.token();
        if self.is_closed() {
            return Err(ClientError::Closed);
        }
        let cancel = self.inner.pool.root.clone();
        self.inner.runtime.spawn(async move {
            let _token = token;
            tokio::select! { biased; () = cancel.cancelled() => Err(ClientError::Closed), result = work => result }
        }).await.map_err(|_| ClientError::Executor)?
    }
    /// Validates and probes `/server`, then acknowledges only after a FULL registry commit.
    /// Returns the probe's discovery with the new identity; only the address is persisted.
    /// # Errors
    /// Returns validation, probe, duplicate/removal identity, or storage errors.
    /// `DiscoveryFailure::classify` sorts probe failures.
    pub async fn add_server(
        &self,
        address: &str,
        added_at: UnixMicros,
    ) -> Result<AddedServer, ClientError> {
        let address = ServerAddress::parse(address)?;
        let this = self.clone();
        self.dispatch(async move {
            let rest = this.inner.transport(&address, None)?;
            let discovery = ServerDiscovery::from_wire(this.inner.request(rest.server()).await?);
            let _guard = this.inner.mutation.lock().await;
            let id = address.id();
            this.inner.registry.add_server(address, added_at).await?;
            this.inner.publish_registry().await?;
            Ok(AddedServer { id, discovery })
        })
        .await
    }
    /// Reorders exactly the visible server set in one FULL commit.
    /// # Errors
    /// Returns invalid-order, closed, or storage errors.
    pub async fn reorder_servers(&self, order: Vec<ServerId>) -> Result<(), ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            let _guard = this.inner.mutation.lock().await;
            this.inner.registry.reorder_servers(order).await?;
            this.inner.publish_registry().await
        })
        .await
    }
    /// Hides a server atomically and runs its recoverable removal jobs.
    /// # Errors
    /// Durable failures are returned; external cleanup failures are published in the registry.
    pub async fn remove_server(&self, id: ServerId) -> Result<(), ClientError> {
        self.remove_server_when(id, false).await.map(|_| ())
    }

    /// Removes a saved server abandoned during sign-in if it still has no visible account.
    /// The empty-account check and hiding the server commit together. Returns whether the
    /// server was removed.
    /// # Errors
    /// Returns closed, missing server, or durable failures.
    pub async fn remove_server_if_empty(&self, id: ServerId) -> Result<bool, ClientError> {
        self.remove_server_when(id, true).await
    }

    async fn remove_server_when(
        &self,
        id: ServerId,
        only_empty: bool,
    ) -> Result<bool, ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            let _guard = this.inner.mutation.lock().await;
            if !this
                .inner
                .removals
                .begin_server_when(id, only_empty)
                .await?
            {
                return Ok(false);
            }
            // Publishing waits for lookups holding the old snapshot to finish registration.
            this.inner.publish_registry().await?;
            this.inner.pool.retire_server(id);
            this.inner.removals.resume().await?;
            this.inner.publish_registry().await?;
            Ok(true)
        })
        .await
    }
    /// Hides an account, revokes handles and runs recoverable cleanup.
    /// # Errors
    /// Returns closed, missing identity, or durable failures; cleanup failures remain observable.
    pub async fn remove_account(&self, id: AccountId) -> Result<(), ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            let _guard = this.inner.mutation.lock().await;
            this.inner.removals.begin_account(id).await?;
            this.inner.publish_registry().await?;
            this.inner.removals.resume().await?;
            this.inner.publish_registry().await
        })
        .await
    }
    /// Retries pending idempotent removals once and publishes remaining typed failures.
    /// # Errors
    /// Returns closed or durable journal failures.
    pub async fn retry_removals(&self) -> Result<(), ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            let _guard = this.inner.mutation.lock().await;
            this.inner.removals.resume().await?;
            this.inner.publish_registry().await
        })
        .await
    }
    /// Selects this server's active account without merging account sessions or caches.
    /// # Errors
    /// Returns invalid identity, closed, or durable commit failures.
    pub async fn set_active_account(
        &self,
        server: ServerId,
        account: Option<AccountId>,
    ) -> Result<(), ClientError> {
        self.select_account(server, account, None).await
    }

    pub(crate) async fn select_account(
        &self,
        server: ServerId,
        account: Option<AccountId>,
        owner: Option<Session>,
    ) -> Result<(), ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            let _guard = this.inner.mutation.lock().await;
            if owner.as_ref().is_some_and(Session::is_closed) {
                return Err(ClientError::Superseded);
            }
            // Check the last committed selection only after earlier mutations have published.
            // An already-shown UI row can be older than a completed account switch.
            if let Some(id) = account
                && id.server() == server
                && this
                    .inner
                    .registry_rx
                    .borrow()
                    .accounts
                    .iter()
                    .any(|saved| saved.id == id && saved.active)
            {
                return Ok(());
            }
            this.inner
                .registry
                .set_active_account(server, account)
                .await?;
            this.inner.publish_registry().await
        })
        .await
    }
    /// Starts a server-scoped sign-in attempt. Successful login returns an account-scoped Session.
    /// # Errors
    /// Returns `NotFound` for an unsaved/hidden server and `Closed` after shutdown.
    pub fn auth(&self, server: ServerId) -> Result<AuthService, ClientError> {
        if self.is_closed() {
            return Err(ClientError::Closed);
        }
        let snapshot = self.inner.registry_rx.borrow();
        let saved = snapshot
            .servers
            .iter()
            .find(|saved| saved.address.id() == server)
            .ok_or(ClientError::NotFound)?;
        Ok(AuthService::for_server(self.clone(), saved.address.clone()))
    }
    /// Observes or replaces a saved account's credential, including during cold startup.
    /// This handle exposes no cached account data.
    /// # Errors
    /// Returns a missing/revoked account or closed client error.
    pub fn account_auth(&self, account: AccountId) -> Result<AuthService, ClientError> {
        Ok(self.account_shell(account)?.auth())
    }

    /// Shortens reconnect backoff after a network or wake hint, including for a saved account
    /// waiting to verify its identity after a transient failure.
    /// # Errors
    /// Returns the account lookup error or `SignedOut` if the account cannot reconnect yet.
    pub fn reconnect_account(&self, account: AccountId) -> Result<(), ClientError> {
        self.account_shell(account)?.reconnect()
    }

    /// Gets an account session after this client has freshly verified its identity. Subscribe
    /// to session changes before looking it up to observe its first admission or replacement.
    /// # Errors
    /// Returns `Unverified` while private access is unavailable, or a missing/revoked account
    /// or closed client error. [`Self::account_auth`] exposes the verification state.
    pub fn session(&self, account: AccountId) -> Result<Session, ClientError> {
        let session = self.account_shell(account)?;
        if !session
            .inner
            .private_ready
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(ClientError::Unverified);
        }
        Ok(session)
    }

    /// Waits for the current account incarnation to verify its identity and load its private
    /// state. A temporary outage may keep this pending; callers may cancel or set a deadline.
    /// The wait ends if this account closes, is replaced, or needs an explicit sign-in.
    /// # Errors
    /// Returns the lookup error, `Closed` for a retired incarnation, or `Unverified` when
    /// verification requires user action.
    pub async fn wait_for_session(&self, account: AccountId) -> Result<Session, ClientError> {
        self.account_shell(account)?.wait_for_private().await
    }

    pub(crate) fn account_shell(&self, account: AccountId) -> Result<Session, ClientError> {
        if self.is_closed() {
            return Err(ClientError::Closed);
        }
        let inner = self
            .inner
            .pool
            .get(account)
            .filter(|session| !session.root.is_cancelled())
            .ok_or(ClientError::NotFound)?;
        Ok(Session {
            inner,
            client: self.clone(),
        })
    }
    pub(crate) async fn restore_accounts(&self) -> Result<(), ClientError> {
        let snapshot = Arc::clone(&self.inner.registry_rx.borrow());
        for account in &snapshot.accounts {
            let Some(server) = snapshot
                .servers
                .iter()
                .find(|server| server.address.id() == account.id.server())
            else {
                return Err(ClientError::NotFound);
            };
            crate::auth::restore(self, server.address.clone(), account.clone()).await?;
        }
        Ok(())
    }
}
impl ClientInner {
    pub async fn publish_registry(&self) -> Result<(), ClientError> {
        let servers = self.registry.servers().await?;
        let mut accounts = Vec::new();
        for server in &servers {
            accounts.extend(self.registry.accounts(server.address.id()).await?);
        }
        let removals = self.removals.pending().await?;
        let sender = self
            .registry_tx
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let sender = sender.as_ref().ok_or(ClientError::Closed)?;
        let version = sender
            .borrow()
            .version
            .checked_add(1)
            .ok_or(ClientError::Closed)?;
        sender.send_replace(Arc::new(RegistrySnapshot {
            version,
            servers,
            accounts,
            removals,
        }));
        Ok(())
    }
    pub fn transport(
        &self,
        address: &ServerAddress,
        credentials: Option<&[u8]>,
    ) -> Result<papo_api::RestClient, ClientError> {
        let snapshot = credentials
            .map(papo_api::CredentialSnapshot::import)
            .transpose()?;
        Ok(match (self.config.insecure_loopback, snapshot.as_ref()) {
            (true, Some(snapshot)) => {
                papo_api::RestClient::loopback_from_snapshot(address.as_str(), snapshot)?
            }
            (true, None) => papo_api::RestClient::loopback(address.as_str())?,
            (false, Some(snapshot)) => {
                papo_api::RestClient::from_snapshot(address.as_str(), snapshot)?
            }
            (false, None) => papo_api::RestClient::new(address.as_str())?,
        })
    }
    pub async fn request<T>(
        &self,
        request: impl Future<Output = Result<T, papo_api::Error>>,
    ) -> Result<T, ClientError> {
        Ok(tokio::time::timeout(self.config.request_timeout, request)
            .await
            .map_err(|_| ClientError::Timeout)??)
    }
}
