//! Authentication translation for one SDK attempt/incarnation; Kotlin never coordinates renewal.

use crate::{error::FfiError, session::FfiSession, subscription::Watch};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Authentication readiness, independent of whether the gateway socket is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAuthState {
    /// A saved account is verifying its stored credential.
    Restoring,
    /// A private server requires its shared password first.
    NeedsServerPassword,
    /// No usable signed-in credential is available.
    SignedOut,
    /// An explicit authentication attempt is running.
    SigningIn,
    /// A stored credential cannot yet be verified because the server is unavailable.
    NeedsServer,
    /// The backend verified this account's identity.
    Ready,
    /// Renewal was refused; explicit sign-in is required.
    Expired,
    /// The SDK supplied a state this binding does not yet represent.
    Unsupported,
}

impl From<sdk::AuthState> for FfiAuthState {
    fn from(value: sdk::AuthState) -> Self {
        match value {
            sdk::AuthState::Restoring => Self::Restoring,
            sdk::AuthState::NeedsServerPassword => Self::NeedsServerPassword,
            sdk::AuthState::SignedOut => Self::SignedOut,
            sdk::AuthState::SigningIn => Self::SigningIn,
            sdk::AuthState::NeedsServer => Self::NeedsServer,
            sdk::AuthState::Ready => Self::Ready,
            sdk::AuthState::Expired => Self::Expired,
            _ => Self::Unsupported,
        }
    }
}

/// A sign-in failure classified by the SDK, plus its exact typed underlying cause.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
#[error("authentication failed")]
pub enum FfiAuthError {
    /// The original typed error plus the SDK's optional sign-in presentation category.
    Failed {
        /// None means the failure is not an authentication-specific classification.
        classification: Option<FfiAuthFailure>,
        /// Sanitized SDK failure; no credential or backend diagnostic text is included.
        reason: FfiError,
    },
}

/// Authentication-specific presentation categories derived by the SDK from exact failures.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiAuthFailure {
    /// Private-server access must be established before user sign-in.
    ServerAccessRequired,
    /// The backend rejected the supplied account or shared-server password.
    InvalidCredentials,
    /// The backend reports that this account is banned.
    Banned,
    /// The requested registration name is already in use.
    UsernameTaken,
    /// The server temporarily limits authentication requests.
    RateLimited,
    /// A usable server response was not received.
    NoResponse,
    /// The SDK supplied a category this binding does not yet represent.
    Unsupported,
}

impl From<sdk::ClientError> for FfiAuthError {
    fn from(value: sdk::ClientError) -> Self {
        let classification = sdk::AuthFailure::classify(&value).map(|failure| match failure {
            sdk::AuthFailure::ServerAccessRequired => FfiAuthFailure::ServerAccessRequired,
            sdk::AuthFailure::InvalidCredentials => FfiAuthFailure::InvalidCredentials,
            sdk::AuthFailure::Banned => FfiAuthFailure::Banned,
            sdk::AuthFailure::UsernameTaken => FfiAuthFailure::UsernameTaken,
            sdk::AuthFailure::RateLimited => FfiAuthFailure::RateLimited,
            sdk::AuthFailure::NoResponse => FfiAuthFailure::NoResponse,
            _ => FfiAuthFailure::Unsupported,
        });
        Self::Failed {
            classification,
            reason: value.into(),
        }
    }
}

/// Backend registration response; creating an account does not sign it in.
#[derive(Clone, uniffi::Record)]
pub struct FfiRegistration {
    /// Backend user identifier, if supplied.
    pub id: Option<String>,
    /// Backend username, if supplied.
    pub username: Option<String>,
    /// Verbatim backend creation timestamp.
    pub created_at: Option<String>,
}

/// One backend connected-device record; absent evidence remains absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiConnectedDevice {
    /// Connection identity used for explicit revocation.
    pub id: Option<String>,
    /// Verbatim backend creation timestamp.
    pub created_at: Option<String>,
    /// Verbatim backend expiry timestamp.
    pub expires_at: Option<String>,
}

/// Device-list evidence from the exact SDK connection generation that requested it.
#[derive(Clone, uniffi::Record)]
pub struct FfiConnectedDevices {
    /// Original SDK generation, for comparison with the owning session's current snapshot.
    pub generation: u64,
    /// Backend connection list; none is distinct from a known empty list.
    pub devices: Option<Vec<FfiConnectedDevice>>,
}

/// Original SDK authentication service, scoped to one server attempt or account incarnation.
#[derive(uniffi::Object)]
pub struct FfiAuth {
    inner: sdk::AuthService,
}

impl FfiAuth {
    pub(crate) fn from_sdk(inner: sdk::AuthService) -> Arc<Self> {
        Arc::new(Self { inner })
    }
}

#[uniffi::export]
impl FfiAuth {
    /// Reads the latest authentication state without performing I/O.
    #[must_use]
    pub fn state(&self) -> FfiAuthState {
        self.inner.state().into()
    }

    /// Observes the initial state followed by SDK publications; intermediate states may coalesce.
    #[must_use]
    pub fn observe(&self) -> Arc<FfiAuthSubscription> {
        Arc::new(FfiAuthSubscription {
            inner: Watch::new(self.inner.subscribe()),
        })
    }

    /// Establishes private-server access without persisting the supplied password.
    /// # Errors
    /// Returns the SDK's typed backend, lifecycle or credential-persistence failure.
    pub async fn server_login(&self, password: String) -> Result<(), FfiAuthError> {
        Ok(self
            .inner
            .server_login(sdk::LoginServerRequest {
                server_password: password,
            })
            .await?)
    }

    /// Registers a user through the backend; registration never implicitly signs in.
    /// # Errors
    /// Returns typed backend, lifecycle, timeout or decoding failures.
    pub async fn register(
        &self,
        username: String,
        password: String,
    ) -> Result<FfiRegistration, FfiAuthError> {
        let response = self
            .inner
            .register(sdk::RegisterRequest { username, password })
            .await?;
        Ok(FfiRegistration {
            id: response.id,
            username: response.username,
            created_at: response.created_at,
        })
    }

    /// Signs in with a local creation timestamp in Unix microseconds. Existing account selection
    /// is preserved; a first account becomes active. The UI may explicitly select the returned session.
    /// # Errors
    /// Returns authentication, identity, storage or credential-uncertainty failures.
    pub async fn login(
        &self,
        username: String,
        password: String,
        created_at_us: i64,
    ) -> Result<Arc<FfiSession>, FfiAuthError> {
        Ok(FfiSession::from_sdk(
            self.inner
                .login_preserving_active_account(
                    sdk::LoginRequest { username, password },
                    sdk::UnixMicros(created_at_us),
                )
                .await?,
        ))
    }
    /// Explicitly renews the verified account's credential through the SDK's renewal owner.
    /// # Errors
    /// Returns signed-out, revoked, backend or credential-persistence failures.
    pub async fn refresh(&self) -> Result<(), FfiError> {
        Ok(self.inner.refresh().await?)
    }

    /// Revokes the remote credential and attempts local sign-out even if remote revocation fails.
    /// # Errors
    /// Returns remote or credential failures; uncertain deletion remains fenced in the SDK.
    pub async fn logout(&self) -> Result<(), FfiError> {
        Ok(self.inner.logout().await?)
    }

    /// Consumes an explicit backend password-reset token; neither token nor password is retained here.
    /// # Errors
    /// Returns typed reset-policy, backend or lifecycle failures.
    pub async fn password_reset(
        &self,
        token: String,
        password: String,
    ) -> Result<(), FfiAuthError> {
        self.inner
            .password_reset(sdk::PasswordResetConsumeRequest { token, password })
            .await?;
        Ok(())
    }
    /// Changes the verified account's password when the backend's reset policy permits it.
    /// # Errors
    /// Returns policy rejection, revoked identity or stale-generation failures.
    pub async fn change_password(&self, password: String) -> Result<(), FfiError> {
        self.inner
            .change_password(sdk::ChangePasswordRequest { password })
            .await?;
        Ok(())
    }
    /// Fetches the account's connected devices with the original requesting generation.
    /// # Errors
    /// Returns signed-out, revoked, stale-generation or typed REST failures.
    pub async fn connected_devices(&self) -> Result<FfiConnectedDevices, FfiError> {
        let response = self.inner.connected_devices().await?;
        Ok(FfiConnectedDevices {
            generation: response.generation.get(),
            devices: response.value.connections.map(|values| {
                values
                    .into_iter()
                    .map(|value| FfiConnectedDevice {
                        id: value.id,
                        created_at: value.created_at,
                        expires_at: value.expires_at,
                    })
                    .collect()
            }),
        })
    }

    /// Revokes the connection identifier specified by the caller using backend semantics.
    /// # Errors
    /// Returns signed-out, revoked, stale-generation or typed REST failures.
    pub async fn drop_connection(&self, connection_id: String) -> Result<Option<i64>, FfiError> {
        Ok(self
            .inner
            .drop_connection(sdk::DropConnectionRequest { connection_id })
            .await?
            .value
            .dropped)
    }
}

/// Cancellable authentication observation; retaining it never creates a replacement session.
#[derive(uniffi::Object)]
pub struct FfiAuthSubscription {
    inner: Watch<sdk::AuthState>,
}

#[uniffi::export]
impl FfiAuthSubscription {
    /// Pulls the initial state or next coalesced publication; none marks source closure or cancellation.
    /// # Errors
    /// Returns `Busy` when another pull is already in progress.
    pub async fn next(&self) -> Result<Option<FfiAuthState>, FfiError> {
        Ok(self.inner.next().await?.map(Into::into))
    }
    /// Wakes any waiting pull and releases its source receiver.
    pub fn cancel(&self) {
        self.inner.close();
    }
}
