//! Exact profile ownership and asynchronous SDK entry points; no parallel account registry or runtime.

use crate::{
    auth::FfiAuth,
    client_config::FfiClientConfig,
    error::FfiError,
    identity::{FfiAccountId, parse_server},
    secret::{FfiSecretStore, SecretBridge},
    session::FfiSession,
    shutdown::FfiShutdownReport,
};
use papo_sdk_ui::sdk;
use std::sync::{Arc, Mutex};

/// Owner of one SDK profile and runtime. Open/shutdown must run off the Kotlin main thread.
/// Close foreign child objects before reopening the profile: SDK capabilities retain leases.
/// Explicitly shut down before releasing the final client reference; implicit SDK drop can join threads.
#[derive(uniffi::Object)]
pub struct FfiClient {
    pub(crate) handle: sdk::ClientHandle,
    owner: Mutex<Option<sdk::Client>>,
}

impl FfiClient {
    /// Single-image native bootstrap. The final host library injects its factories directly;
    /// there is no global registry or cross-dynamic-library Rust static assumption.
    /// # Errors
    /// Preserves configuration, ownership and startup failures from the SDK.
    pub fn open_native(
        config: FfiClientConfig,
        store: Arc<dyn FfiSecretStore>,
        native: sdk::ClientConfig,
    ) -> Result<Arc<Self>, FfiError> {
        let settings = config.apply(native)?;
        let owner = sdk::Client::open(
            sdk::DataRoot::new(config.data_root),
            Arc::new(SecretBridge(store)),
            settings,
        )?;
        Ok(Arc::new(Self {
            handle: owner.handle(),
            owner: Mutex::new(Some(owner)),
        }))
    }
}

#[uniffi::export]
impl FfiClient {
    /// Returns when local recovery is ready; saved accounts verify independently afterward.
    /// This constructor has no native call engine, voice recorder or media exporter.
    /// # Errors
    /// Returns invalid configuration, profile ownership, runtime-context or SDK startup failures.
    #[uniffi::constructor]
    pub fn open(
        config: FfiClientConfig,
        store: Arc<dyn FfiSecretStore>,
    ) -> Result<Arc<Self>, FfiError> {
        Self::open_native(config, store, sdk::ClientConfig::default())
    }

    /// Whether the SDK has revoked client admission, including shutdown already in progress.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    /// Waits for actual SDK shutdown on the caller's external worker. No callback drain is
    /// claimed: observers execute in Kotlin and platform credential work has its own fence.
    /// # Errors
    /// Returns `Busy` for concurrent shutdown, `Closed` after completion, or a typed SDK failure.
    /// A call from any Tokio runtime returns `RuntimeContext` before changing ownership.
    pub fn shutdown(&self) -> Result<FfiShutdownReport, FfiError> {
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(FfiError::RuntimeContext);
        }
        let mut owner = self.owner.try_lock().map_err(|_| FfiError::Busy)?;
        let report = owner.as_mut().ok_or(FfiError::Closed)?.shutdown()?;
        owner.take();
        Ok(report.into())
    }

    /// Opens an authentication attempt for an already saved server.
    /// # Errors
    /// Returns malformed identity, missing server or closed-client failures.
    pub fn auth(&self, server_id: String) -> Result<Arc<FfiAuth>, FfiError> {
        Ok(FfiAuth::from_sdk(
            self.handle.auth(parse_server(&server_id)?)?,
        ))
    }

    /// Opens authentication for the exact saved account incarnation, including restoration.
    /// # Errors
    /// Returns malformed identity, missing account or closed-client failures.
    pub fn account_auth(&self, account: FfiAccountId) -> Result<Arc<FfiAuth>, FfiError> {
        Ok(FfiAuth::from_sdk(
            self.handle.account_auth(account.try_into()?)?,
        ))
    }

    /// Returns the current verified session without waiting for restoration or sign-in.
    /// # Errors
    /// Returns malformed identity, missing/unverified account or closed-client failures.
    pub fn session(&self, account: FfiAccountId) -> Result<Arc<FfiSession>, FfiError> {
        Ok(FfiSession::from_sdk(
            self.handle.session(account.try_into()?)?,
        ))
    }

    /// This wait belongs to the account incarnation captured by the SDK at admission.
    /// # Errors
    /// Returns identity, closure or replacement errors instead of returning another incarnation.
    pub async fn wait_for_session(
        &self,
        account: FfiAccountId,
    ) -> Result<Arc<FfiSession>, FfiError> {
        Ok(FfiSession::from_sdk(
            self.handle.wait_for_session(account.try_into()?).await?,
        ))
    }

    /// Asks the SDK to reconnect this account; connection generations remain SDK-owned.
    /// # Errors
    /// Returns malformed identity, unavailable account or closed-client failures.
    pub fn reconnect_account(&self, account: FfiAccountId) -> Result<(), FfiError> {
        Ok(self.handle.reconnect_account(account.try_into()?)?)
    }

    /// Durably hides the account and runs its recoverable credential/cache cleanup job.
    /// # Errors
    /// Returns identity, storage or cleanup failures; unfinished work remains in removal jobs.
    pub async fn remove_account(&self, account: FfiAccountId) -> Result<(), FfiError> {
        Ok(self.handle.remove_account(account.try_into()?).await?)
    }

    /// Durably hides the server and removes its accounts before final server cleanup.
    /// # Errors
    /// Returns identity, storage or cleanup failures; unfinished work remains recoverable.
    pub async fn remove_server(&self, server_id: String) -> Result<(), FfiError> {
        Ok(self.handle.remove_server(parse_server(&server_id)?).await?)
    }

    /// Removes a server only if the SDK atomically finds no saved account on it.
    /// Returns false when the server is retained because an account exists.
    /// # Errors
    /// Returns malformed identity, storage or cleanup failures.
    pub async fn remove_server_if_empty(&self, server_id: String) -> Result<bool, FfiError> {
        Ok(self
            .handle
            .remove_server_if_empty(parse_server(&server_id)?)
            .await?)
    }

    /// Reorders the full saved-server list in the SDK's durable registry.
    /// # Errors
    /// Returns malformed identities, an incomplete/duplicate order or storage/lifecycle failures.
    pub async fn reorder_servers(&self, server_ids: Vec<String>) -> Result<(), FfiError> {
        let order = server_ids
            .iter()
            .map(|id| parse_server(id))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(self.handle.reorder_servers(order).await?)
    }

    /// Sets this server's selected account; none clears selection without removing accounts.
    /// # Errors
    /// Returns malformed or mismatched identities and SDK storage/lifecycle failures.
    pub async fn set_active_account(
        &self,
        server_id: String,
        account: Option<FfiAccountId>,
    ) -> Result<(), FfiError> {
        Ok(self
            .handle
            .set_active_account(
                parse_server(&server_id)?,
                account.map(TryInto::try_into).transpose()?,
            )
            .await?)
    }

    /// Resumes the SDK's persisted cleanup jobs in their existing order.
    /// # Errors
    /// Returns the typed SDK cleanup or lifecycle failure without discarding unfinished jobs.
    pub async fn retry_removals(&self) -> Result<(), FfiError> {
        Ok(self.handle.retry_removals().await?)
    }
}
