//! Opt-in generated-language credential proof using the real SDK uncertainty boundary and runtime.
//!
//! Every method that waits runs on a foreign worker. These test-only entry points never ship in
//! the production Android image. Fixture generations are isolated in a disposable profile.

use crate::{
    error::FfiError,
    secret::{FfiSecretKey, FfiSecretStore, SecretBridge, SecretBytes},
};
use papo_sdk_ui::sdk::{self as sdk, secret::SecretStoreBoundary};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Drives the actual SDK credential boundary through generated Kotlin callbacks.
#[derive(uniffi::Object)]
pub struct FfiCredentialProof {
    owner: Mutex<Option<sdk::Client>>,
    boundary: SecretStoreBoundary,
    key: sdk::secret::SecretKey,
    current: Mutex<Option<CancellationToken>>,
}

#[uniffi::export]
impl FfiCredentialProof {
    /// Opens a disposable SDK profile and activates one fixture credential generation.
    ///
    /// # Errors
    /// Preserves profile, runtime and credential admission failures.
    #[uniffi::constructor]
    pub fn open(
        directory: String,
        store: Arc<dyn FfiSecretStore>,
        key: FfiSecretKey,
        timeout_ms: u64,
    ) -> Result<Arc<Self>, FfiError> {
        if timeout_ms == 0 {
            return Err(FfiError::InvalidInput);
        }
        let key = sdk::secret::SecretKey::new(
            key.account.try_into()?,
            sdk::secret::CredentialGeneration::new(key.generation),
        );
        let bridge = Arc::new(SecretBridge(store));
        let owner = sdk::Client::open(
            sdk::DataRoot::new(directory),
            bridge.clone(),
            sdk::ClientConfig::default(),
        )?;
        let boundary = SecretStoreBoundary::new(bridge, Duration::from_millis(timeout_ms));
        boundary
            .activate(key.account(), key.generation())
            .map_err(credential_error)?;
        Ok(Arc::new(Self {
            owner: Mutex::new(Some(owner)),
            boundary,
            key,
            current: Mutex::new(None),
        }))
    }

    /// Returns only a fenced read when this key has an uncertain previous mutation.
    ///
    /// # Errors
    /// Preserves typed SDK uncertainty and its underlying cause.
    pub fn read(&self) -> Result<Option<SecretBytes>, FfiError> {
        self.run(|owner, cancel| {
            let result = owner.block_on(self.boundary.read(self.key, cancel))?;
            result
                .map(|value| value.map(|value| SecretBytes(value.expose().to_vec())))
                .map_err(credential_error)
        })
    }

    /// Writes through the actual cancellation/deadline/uncertainty owner.
    ///
    /// # Errors
    /// A canceled or timed-out admitted mutation returns `Credential::Uncertain`.
    pub fn write(&self, value: SecretBytes) -> Result<(), FfiError> {
        self.run(|owner, cancel| {
            owner
                .block_on(self.boundary.write(
                    self.key,
                    sdk::secret::SecretValue::new(value.0),
                    cancel,
                ))?
                .map_err(credential_error)
        })
    }

    /// Deletes through the actual SDK read-back fence.
    ///
    /// # Errors
    /// An unfenced absence cannot acknowledge deletion.
    pub fn delete(&self) -> Result<(), FfiError> {
        self.run(|owner, cancel| {
            owner
                .block_on(self.boundary.delete(self.key, cancel))?
                .map_err(credential_error)
        })
    }

    /// Cancels the currently admitted SDK waiter without claiming its platform effects stopped.
    pub fn cancel_current(&self) {
        if let Ok(current) = self.current.lock()
            && let Some(cancel) = current.as_ref()
        {
            cancel.cancel();
        }
    }

    /// Whether the real SDK requires a fenced read-back before another use.
    ///
    /// # Errors
    /// Preserves generation/admission failure.
    pub fn is_uncertain(&self) -> Result<bool, FfiError> {
        self.boundary
            .state(self.key)
            .map(|state| state == sdk::secret::CredentialState::Uncertain)
            .map_err(credential_error)
    }

    /// Finishes the disposable SDK runtime on the caller's external worker.
    ///
    /// # Errors
    /// Refuses a concurrent proof operation or a runtime-context shutdown.
    pub fn shutdown(&self) -> Result<(), FfiError> {
        let mut owner = self.owner.try_lock().map_err(|_| FfiError::Busy)?;
        if let Some(client) = owner.as_mut() {
            client.shutdown()?;
            owner.take();
        }
        Ok(())
    }
}

impl FfiCredentialProof {
    fn run<T>(
        &self,
        operation: impl FnOnce(&sdk::Client, &CancellationToken) -> Result<T, FfiError>,
    ) -> Result<T, FfiError> {
        let owner = self.owner.try_lock().map_err(|_| FfiError::Busy)?;
        let owner = owner.as_ref().ok_or(FfiError::Closed)?;
        let cancel = CancellationToken::new();
        *self.current.lock().map_err(|_| FfiError::Executor)? = Some(cancel.clone());
        let result = operation(owner, &cancel);
        self.current
            .lock()
            .map_err(|_| FfiError::Executor)?
            .take();
        result
    }
}

fn credential_error(value: sdk::secret::SecretError) -> FfiError {
    FfiError::Credential {
        reason: value.into(),
    }
}
