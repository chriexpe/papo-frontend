//! Finite setup controls on the existing loopback fixture; all client behavior uses production FFI.

use std::sync::Arc;

use papo_sdk_ui::sdk;

use crate::{
    discovery::{FfiAddedServer, FfiServerDiscovery},
    error::FfiError,
    production_proof::{FfiProductionProof, FfiProofServer},
    production_proof_hold::FfiProofHold,
    production_proof_seed::failure,
    provisioning::{FfiServerSetup, FfiServerSetupError},
};

/// One existing backend route whose reply can be held or refused in a setup proof.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiProofSetupStep {
    /// Registration can create a user before its reply reaches the client.
    RegisterOwner,
    /// Authenticated singleton creation can commit before its reply reaches the client.
    CreateServer,
    /// Temporary-cookie logout is independent of the creation acknowledgment.
    Logout,
}

impl FfiProofSetupStep {
    fn path(self) -> &'static str {
        match self {
            Self::RegisterOwner => "/auth/register",
            Self::CreateServer => "/server",
            Self::Logout => "/auth/logout",
        }
    }
}

/// Counts only; no address, cookie, password or request body crosses this proof surface.
#[derive(Clone, uniffi::Record)]
pub struct FfiProofSetupCounts {
    /// Observed registration requests.
    pub registrations: u64,
    /// Observed user login requests.
    pub logins: u64,
    /// Observed singleton creation requests.
    pub creations: u64,
    /// Committed fixture server rows.
    pub created: u64,
    /// Observed temporary/ordinary logout requests.
    pub logouts: u64,
    /// Still-active connections for the explicitly named proof user.
    pub active_sessions: u64,
}

impl FfiProductionProof {
    async fn setup_address(&self, server: FfiProofServer) -> Result<String, FfiServerSetupError> {
        self.with_server(server, |server| async move { Ok(server.base_url()) })
            .await
            .map_err(client_failure)
    }
}

#[uniffi::export]
impl FfiProductionProof {
    /// Removes this empty saved-server fixture and prepares unconfigured backend state before
    /// login. Existing registered fixture users remain. Returns a real SDK-discovered capability.
    ///
    /// # Errors
    /// Refuses a fixture with saved/active accounts and preserves actual discovery/lifecycle failures.
    pub async fn prepare_initial_server(
        &self,
        server: FfiProofServer,
    ) -> Result<Arc<FfiServerSetup>, FfiServerSetupError> {
        let address = self.setup_address(server).await?;
        let client = self.client().map_err(client_failure)?;
        let id = sdk::ServerAddress::parse(&address)
            .map_err(|_| client_failure(FfiError::InvalidInput))?
            .id();
        let removed = client
            .handle
            .remove_server_if_empty(id)
            .await
            .map_err(|error| client_failure(error.into()))?;
        if !removed {
            return Err(client_failure(FfiError::InvalidInput));
        }
        self.with_server(server, |server| async move {
            server.prepare_initial_setup().await.map_err(failure)
        })
        .await
        .map_err(client_failure)?;
        client.prepare_server_setup(address).await
    }

    /// Performs another real discovery without resetting fixture state or reusing an old capability.
    /// # Errors
    /// Returns the same typed configured/discovery outcomes as production setup admission.
    pub async fn rediscover_initial_server(
        &self,
        server: FfiProofServer,
    ) -> Result<Arc<FfiServerSetup>, FfiServerSetupError> {
        self.client()
            .map_err(client_failure)?
            .prepare_server_setup(self.setup_address(server).await?)
            .await
    }

    /// Uses ordinary public discovery after the setup result, without saving anything.
    /// # Errors
    /// Preserves actual discovery and lifecycle failures.
    pub async fn discover_provisioned_server(
        &self,
        server: FfiProofServer,
    ) -> Result<FfiServerDiscovery, FfiServerSetupError> {
        self.client()
            .map_err(client_failure)?
            .discover(self.setup_address(server).await?)
            .await
            .map_err(|reason| FfiServerSetupError::Discovery { reason })
    }

    /// Performs the separate normal add-server operation, preserving its canonical identity.
    /// # Errors
    /// Preserves real discovery, duplicate, lifecycle and registry failures.
    pub async fn add_provisioned_server(
        &self,
        server: FfiProofServer,
    ) -> Result<FfiAddedServer, FfiServerSetupError> {
        self.client()
            .map_err(client_failure)?
            .add_server(self.setup_address(server).await?, 0)
            .await
            .map_err(|reason| FfiServerSetupError::Discovery { reason })
    }

    /// Holds one actual backend response after applying its mutation; dropping releases it.
    /// # Errors
    /// Returns fixture retirement or failure to install the finite barrier.
    pub async fn hold_initial_setup(
        &self,
        server: FfiProofServer,
        step: FfiProofSetupStep,
    ) -> Result<Arc<FfiProofHold>, FfiError> {
        let hold = self
            .with_server(server, move |server| async move {
                server
                    .hold_next_rest("POST", step.path())
                    .await
                    .map_err(failure)
            })
            .await?;
        self.make_hold(hold)
    }

    /// Injects one ambiguous 503 on the chosen actual route; no retry or response is synthesized.
    /// # Errors
    /// Returns fixture retirement or script-installation failure.
    pub async fn fail_initial_setup(
        &self,
        server: FfiProofServer,
        step: FfiProofSetupStep,
    ) -> Result<(), FfiError> {
        self.with_server(server, move |server| async move {
            server
                .fail_next_rest("POST", step.path(), 503)
                .await
                .map_err(failure)
        })
        .await
    }

    /// Reads content-free backend counters and active sessions for one named proof user.
    /// # Errors
    /// Returns fixture retirement or task failure.
    pub async fn initial_setup_counts(
        &self,
        server: FfiProofServer,
        username: String,
    ) -> Result<FfiProofSetupCounts, FfiError> {
        self.with_server(server, move |server| async move {
            let counts = server.setup_request_counts().await;
            let active_sessions = server.active_sessions(&username).await as u64;
            Ok(FfiProofSetupCounts {
                registrations: counts.registrations,
                logins: counts.logins,
                creations: counts.creations,
                created: counts.created,
                logouts: counts.logouts,
                active_sessions,
            })
        })
        .await
    }
}

fn client_failure(reason: FfiError) -> FfiServerSetupError {
    FfiServerSetupError::Client { reason }
}
