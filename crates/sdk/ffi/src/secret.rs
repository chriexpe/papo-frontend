//! Asynchronous foreign credentials; Kotlin owns secure I/O and SDK owns generations and uncertainty.

use crate::identity::FfiAccountId;
use papo_sdk_ui::sdk::secret as sdk;
use std::sync::Arc;

/// An explicit, redacted credential transfer. Never derive `Debug` or user-visible formatting.
#[derive(Clone)]
pub struct SecretBytes(pub(crate) Vec<u8>);

uniffi::custom_type!(SecretBytes, Vec<u8>, {
    lower: |value| value.0,
    try_lift: |value| Ok(SecretBytes(value)),
});

/// The complete SDK-allocated OS entry identity. Generations must never be discarded.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSecretKey {
    /// Exact backend account whose durable credential generation allocated this entry.
    pub account: FfiAccountId,
    /// Durable generation suffix; it is never an account-selection or connection generation.
    pub generation: u64,
}

impl From<sdk::SecretKey> for FfiSecretKey {
    fn from(value: sdk::SecretKey) -> Self {
        Self {
            account: value.account().into(),
            generation: value.generation().get(),
        }
    }
}

/// `settled` promises every earlier mutation of this exact key has completed, including
/// work whose waiter was cancelled or belonged to a previous bridge instance.
#[derive(Clone, uniffi::Record)]
pub struct FfiSecretRead {
    /// The exact entry's secret, or absence established by the platform read.
    pub value: Option<SecretBytes>,
    /// Whether every earlier write/delete of this key has completed before this read.
    pub settled: bool,
}

/// Sanitized platform credential failures; platform exception messages never cross this boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiSecretStoreError {
    /// The secure store cannot currently service requests.
    #[error("credential store unavailable")]
    Unavailable,
    /// Platform policy or account permissions denied access.
    #[error("credential store access denied")]
    AccessDenied,
    /// An unclassified platform or foreign callback failure occurred.
    #[error("credential store failed")]
    Failed,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for FfiSecretStoreError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed
    }
}

impl From<FfiSecretStoreError> for sdk::SecretStoreError {
    fn from(value: FfiSecretStoreError) -> Self {
        match value {
            FfiSecretStoreError::Unavailable => Self::Unavailable,
            FfiSecretStoreError::AccessDenied => Self::AccessDenied,
            FfiSecretStoreError::Failed => Self::Failed,
        }
    }
}

/// Async callbacks only: constructing/polling a platform operation must never perform
/// blocking OS I/O. A cancelled waiter does not prove its OS mutation stopped.
#[uniffi::export(with_foreign)]
#[async_trait::async_trait]
pub trait FfiSecretStore: Send + Sync {
    /// Reads one exact key and reports whether earlier platform mutations have settled.
    /// # Errors
    /// Returns a sanitized availability, authorization or platform failure.
    async fn read(&self, key: FfiSecretKey) -> Result<FfiSecretRead, FfiSecretStoreError>;

    /// Writes only the supplied generation-qualified key; completion must mean OS work settled.
    /// # Errors
    /// Returns a sanitized platform failure. Cancellation alone proves no mutation outcome.
    async fn write(&self, key: FfiSecretKey, value: SecretBytes)
    -> Result<(), FfiSecretStoreError>;

    /// Removes only the supplied key, treating an already absent entry as successful deletion.
    /// # Errors
    /// Returns a sanitized platform failure. Cancelled work must remain visible to read fencing.
    async fn delete(&self, key: FfiSecretKey) -> Result<(), FfiSecretStoreError>;
}

pub(crate) struct SecretBridge(pub(crate) Arc<dyn FfiSecretStore>);

impl sdk::SecretStore for SecretBridge {
    fn read(&self, key: sdk::SecretKey) -> sdk::SecretFuture<'_, sdk::SecretRead> {
        Box::pin(async move {
            let read = self
                .0
                .read(key.into())
                .await
                .map_err(sdk::SecretStoreError::from)?;
            let value = read.value.map(|value| sdk::SecretValue::new(value.0));
            Ok(if read.settled {
                sdk::SecretRead::settled(value)
            } else {
                sdk::SecretRead::unfenced(value)
            })
        })
    }

    fn write(&self, key: sdk::SecretKey, value: sdk::SecretValue) -> sdk::SecretFuture<'_, ()> {
        Box::pin(async move {
            self.0
                .write(key.into(), SecretBytes(value.expose().to_vec()))
                .await
                .map_err(Into::into)
        })
    }

    fn delete(&self, key: sdk::SecretKey) -> sdk::SecretFuture<'_, ()> {
        Box::pin(async move { self.0.delete(key.into()).await.map_err(Into::into) })
    }
}
