//! Original discovery-scoped setup capability; the SDK owns authentication and mutation policy.

use std::sync::Arc;

use papo_sdk_ui::sdk;

use crate::{
    auth::{FfiAuthError, FfiRegistration},
    client::FfiClient,
    discovery::FfiDiscoveryError,
    error::FfiError,
    provisioning_records::{FfiCreateServerRequest, FfiServerSetupOutcome},
    secret::SecretBytes,
};

/// Discovery/admission or initial-owner registration failure, with no credential text.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
#[error("initial server setup failed")]
pub enum FfiServerSetupError {
    /// The exact server already has its initial configuration.
    AlreadyConfigured,
    /// The original capability was released or already admitted a creation attempt.
    Consumed,
    /// Secret input was not UTF-8; no SDK request was admitted.
    InvalidInput,
    /// Original shared discovery classification and underlying failure.
    Discovery {
        /// Validation, request or lifecycle failure from the SDK discovery owner.
        reason: FfiDiscoveryError,
    },
    /// The backend definitely refused registration, or it was not dispatched.
    RegistrationRejected {
        /// Existing authentication classification and exact sanitized cause.
        reason: FfiAuthError,
    },
    /// Registration may have created the user; an automatic retry is unsafe.
    RegistrationUnknown {
        /// Existing authentication classification and exact sanitized cause.
        reason: FfiAuthError,
    },
    /// The client ended admission before registration dispatch.
    Client {
        /// Exact typed client lifecycle cause.
        reason: FfiError,
    },
    /// A private server needs a password; nothing was dispatched and the capability is unused.
    PrivateWithoutPassword,
    /// A future SDK failure not represented by this binding.
    Unsupported,
}

impl From<sdk::ServerSetupError> for FfiServerSetupError {
    fn from(value: sdk::ServerSetupError) -> Self {
        match value {
            sdk::ServerSetupError::AlreadyConfigured => Self::AlreadyConfigured,
            sdk::ServerSetupError::Consumed => Self::Consumed,
            sdk::ServerSetupError::PrivateWithoutPassword => Self::PrivateWithoutPassword,
            sdk::ServerSetupError::Discovery(reason) => Self::Discovery {
                reason: reason.into(),
            },
            sdk::ServerSetupError::RegistrationRejected(reason) => Self::RegistrationRejected {
                reason: reason.into(),
            },
            sdk::ServerSetupError::RegistrationUnknown(reason) => Self::RegistrationUnknown {
                reason: reason.into(),
            },
            sdk::ServerSetupError::Client(reason) => Self::Client {
                reason: reason.into(),
            },
            _ => Self::Unsupported,
        }
    }
}

/// One original SDK unconfigured-server discovery, never an authenticated account.
#[derive(uniffi::Object)]
pub struct FfiServerSetup {
    pub(crate) inner: sdk::ServerSetup,
}

impl FfiServerSetup {
    pub(crate) fn from_sdk(inner: sdk::ServerSetup) -> Arc<Self> {
        Arc::new(Self { inner })
    }
}

#[uniffi::export]
impl FfiClient {
    /// Admits setup only for Papo's exact unconfigured response on this canonical address.
    /// No server, account, credential or socket is installed.
    ///
    /// # Errors
    /// Returns configured, address, classified discovery or closed-client failure.
    pub async fn prepare_server_setup(
        &self,
        address: String,
    ) -> Result<Arc<FfiServerSetup>, FfiServerSetupError> {
        Ok(FfiServerSetup::from_sdk(
            self.handle.prepare_server_setup(&address).await?,
        ))
    }
}

#[uniffi::export]
impl FfiServerSetup {
    /// Canonical server identity captured by the original discovery; it is not a saved row.
    #[must_use]
    pub fn server_id(&self) -> String {
        self.inner.server_id().to_string()
    }

    /// True after release or creation admission across all references to this capability.
    #[must_use]
    pub fn is_consumed(&self) -> bool {
        self.inner.is_consumed()
    }

    /// Invalidates an unused capability. It cannot undo or replay an admitted mutation.
    pub fn release(&self) {
        self.inner.release();
    }

    /// Registers an initial owner through the original SDK auth owner, without signing in.
    /// Existing accounts skip registration. Cancellation of an admitted wait may leave a
    /// registered user; neither the SDK nor this wrapper repeats the request automatically.
    ///
    /// # Errors
    /// Returns consumed, definite/uncertain registration, invalid UTF-8 or client failure.
    pub async fn register_owner(
        &self,
        username: String,
        password: SecretBytes,
    ) -> Result<FfiRegistration, FfiServerSetupError> {
        let response = self
            .inner
            .register_owner(sdk::RegisterRequest {
                username,
                password: secret_text(password)?,
            })
            .await?;
        Ok(FfiRegistration {
            id: response.id,
            username: response.username,
            created_at: response.created_at,
        })
    }

    /// Consumes the original capability for one verified bootstrap login and creation attempt.
    /// Cleanup has its own typed result; creation never creates a normal SDK session. Add the
    /// configured server and sign in explicitly afterward, including private-server access.
    ///
    /// Every request uses SDK deadlines. Canceling the foreign wait does not roll back or retry
    /// admitted work; bounded SDK cleanup continues unless client shutdown interrupts it. After
    /// uncertainty, explicit read-only discovery reports current configuration, not which attempt won.
    ///
    /// # Errors
    /// Returns consumed or invalid UTF-8 input. Admitted outcomes are in the returned typed record.
    pub async fn provision(
        &self,
        username: String,
        password: SecretBytes,
        request: FfiCreateServerRequest,
    ) -> Result<FfiServerSetupOutcome, FfiServerSetupError> {
        Ok(self
            .inner
            .provision(
                sdk::LoginRequest {
                    username,
                    password: secret_text(password)?,
                },
                request.into_sdk()?,
            )
            .await?
            .into())
    }
}

pub(crate) fn secret_text(value: SecretBytes) -> Result<String, FfiServerSetupError> {
    String::from_utf8(value.0).map_err(|_| FfiServerSetupError::InvalidInput)
}
