//! Initial server setup through the existing discovery and ephemeral authentication owners.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use crate::{AuthService, ClientError, ClientHandle, DiscoveryFailure, ServerAddress, ServerId};

pub use papo_api::wire::{CreateServerRequest, CreateServerResponse};

/// A setup capability admitted by this client's exact unconfigured-server discovery.
///
/// The canonical address is immutable. Clones share one creation attempt; the backend's
/// setup-once constraint decides races with other clients. No server, account or credential
/// is saved by this capability. Add the configured server and sign in separately afterward.
#[derive(Clone)]
pub struct ServerSetup {
    pub(crate) auth: AuthService,
    pub(crate) consumed: Arc<AtomicBool>,
}

impl std::fmt::Debug for ServerSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerSetup")
            .field("consumed", &self.is_consumed())
            .finish_non_exhaustive()
    }
}

/// Failure before a server-creation outcome is available.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ServerSetupError {
    /// Discovery succeeded: this server already has its initial configuration.
    #[error("server already configured")]
    AlreadyConfigured,
    /// This exact capability was released or already admitted its creation attempt.
    #[error("server setup capability consumed")]
    Consumed,
    /// Address validation or discovery failed; existing discovery categories still apply.
    #[error("server setup discovery failed")]
    Discovery(#[source] ClientError),
    /// Owner registration was definitely refused or not dispatched. No creation was attempted.
    #[error("setup owner registration rejected")]
    RegistrationRejected(#[source] ClientError),
    /// Registration may have created the user. Never automatically repeat it.
    #[error("setup owner registration outcome unknown")]
    RegistrationUnknown(#[source] ClientError),
    /// Client admission ended before registration could be dispatched.
    #[error("server setup client unavailable")]
    Client(#[source] ClientError),
    /// The request would create a private server with no password, which nobody (the owner
    /// included) could ever sign in to: the backend stores it without a password hash. Nothing
    /// was dispatched and the capability is still unused. Ask for a password, or make it public.
    #[error("private server setup needs a password")]
    PrivateWithoutPassword,
}

/// Remote cleanup of the temporary login used only for initial setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SetupCredentialCleanup {
    /// Login was not dispatched, or a definite refusal left no session cookie.
    NotRequired,
    /// The backend acknowledged logout of the exact temporary cookie.
    Revoked,
    /// Login or logout was ambiguous, or client shutdown interrupted cleanup. No credential
    /// was persisted; a remote connection may remain until backend expiry or explicit revocation.
    Unconfirmed,
}

/// Creation result, independent of whether temporary credential cleanup succeeded.
#[non_exhaustive]
pub enum ServerSetupResult {
    /// The backend acknowledged creation. Optional response fields remain optional; this is
    /// neither public discovery nor proof of an ordinary signed-in account.
    Created(CreateServerResponse),
    /// The backend's exact setup-once conflict. This does not establish who created the server.
    AlreadyConfigured,
    /// Bootstrap login or identity verification failed; `POST /server` was never dispatched.
    AuthenticationFailed(ClientError),
    /// Creation was not dispatched, including client closure before request admission.
    NotDispatched(ClientError),
    /// The backend definitely refused creation. It still owns authorization and validation.
    Rejected(ClientError),
    /// Creation may have succeeded. Read-only rediscovery can establish current configuration,
    /// but cannot attribute it to this attempt; never automatically replay the mutation.
    Unknown(ClientError),
}

impl std::fmt::Debug for ServerSetupResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Created(_) => f.write_str("Created"),
            Self::AlreadyConfigured => f.write_str("AlreadyConfigured"),
            Self::AuthenticationFailed(error) => {
                f.debug_tuple("AuthenticationFailed").field(error).finish()
            }
            Self::NotDispatched(error) => f.debug_tuple("NotDispatched").field(error).finish(),
            Self::Rejected(error) => f.debug_tuple("Rejected").field(error).finish(),
            Self::Unknown(error) => f.debug_tuple("Unknown").field(error).finish(),
        }
    }
}

/// One original-server creation outcome and the independent ephemeral credential cleanup.
#[derive(Debug)]
pub struct ServerSetupOutcome {
    /// Canonical SDK server identity captured at discovery; no registry row is implied.
    pub server: ServerId,
    /// Backend acknowledgment, refusal or uncertainty for this one creation attempt.
    pub result: ServerSetupResult,
    /// Whether the temporary login was definitely revoked.
    pub credentials: SetupCredentialCleanup,
}

impl ClientHandle {
    /// Probes an address and admits setup only for Papo's exact unconfigured-server response.
    ///
    /// This preserves canonical address validation and the normal transport policy. It saves
    /// nothing and grants no authorization: registration, login and creation still reach the
    /// backend separately. A configured response produces [`ServerSetupError::AlreadyConfigured`].
    ///
    /// # Errors
    /// Returns typed configured, address, discovery or closed-client failures.
    pub async fn prepare_server_setup(
        &self,
        address: &str,
    ) -> Result<ServerSetup, ServerSetupError> {
        let address = ServerAddress::parse(address)
            .map_err(ClientError::from)
            .map_err(ServerSetupError::Discovery)?;
        let this = self.clone();
        let discovered = self
            .dispatch(async move {
                let rest = this.inner.transport(&address, None)?;
                match this.inner.request(rest.server()).await {
                    Ok(_) => Ok(None),
                    Err(error)
                        if DiscoveryFailure::classify(&error)
                            == Some(DiscoveryFailure::NotSetUp) =>
                    {
                        Ok(Some(address))
                    }
                    Err(error) => Err(error),
                }
            })
            .await
            .map_err(ServerSetupError::Discovery)?
            .ok_or(ServerSetupError::AlreadyConfigured)?;
        Ok(ServerSetup {
            auth: AuthService::for_server(self.clone(), discovered),
            consumed: Arc::default(),
        })
    }
}

impl ServerSetup {
    /// The original canonical identity, available before any server is saved.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.auth.address.id()
    }

    /// Whether every clone has lost permission to admit another creation attempt.
    #[must_use]
    pub fn is_consumed(&self) -> bool {
        self.consumed.load(Ordering::Acquire)
    }

    /// Invalidates an unused capability. It does not undo registration or abort/replay a
    /// creation already admitted on the SDK runtime. Dropping the last handle also never replays.
    pub fn release(&self) {
        self.consumed.store(true, Ordering::Release);
    }

    /// Creates the initial owner account without signing in or persisting credentials.
    ///
    /// Existing accounts can skip this step and supply their credentials to [`Self::provision`].
    /// Registration serializes with this capability's creation attempt. A successful registration
    /// does not configure the server or consume the capability. Cancellation of the caller's wait
    /// cannot retract an admitted registration; its backend outcome may then be unknown.
    ///
    /// # Errors
    /// Returns consumed, explicit registration refusal, uncertain registration, or client failure.
    pub async fn register_owner(
        &self,
        request: crate::RegisterRequest,
    ) -> Result<crate::RegisterResponse, ServerSetupError> {
        self.auth
            .register_setup_owner(self.consumed.clone(), request)
            .await
    }

    /// Consumes this capability for one login, verified identity, creation and bounded logout.
    ///
    /// Backend validation owns every request field, including omitted visibility/icon values; the
    /// one combination it would accept but leave unusable is refused first (see Errors). No ordinary session, saved server, saved account, gateway or credential-store write
    /// is created. A known creation acknowledgment remains known even if cleanup is interrupted.
    ///
    /// Each request uses the client's configured deadline. Dropping/canceling the caller's wait
    /// leaves admitted work on the existing SDK runtime to finish its bounded cleanup; client
    /// shutdown can interrupt it. Neither event retries a mutation. The capability stays consumed
    /// after any outcome; perform fresh discovery explicitly before considering another attempt.
    ///
    /// # Errors
    /// Returns [`ServerSetupError::PrivateWithoutPassword`] for a private request (`public` not
    /// `Some(true)`, which the backend reads as private) with no password, before consuming the
    /// capability. Returns [`ServerSetupError::Consumed`] if this capability already admitted an
    /// attempt or was released. Admitted failures are typed in [`ServerSetupOutcome`].
    pub async fn provision(
        &self,
        login: crate::LoginRequest,
        request: CreateServerRequest,
    ) -> Result<ServerSetupOutcome, ServerSetupError> {
        // The pinned backend hashes a password only when one is sent, so an omitted password on
        // a private server stores one nobody can enter (backend ask B-056). An empty password is
        // still sent: the backend refuses it with a typed error.
        if request.public != Some(true) && request.password.is_none() {
            return Err(ServerSetupError::PrivateWithoutPassword);
        }
        self.consumed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ServerSetupError::Consumed)?;
        Ok(self.auth.provision_server(login, request).await)
    }
}
