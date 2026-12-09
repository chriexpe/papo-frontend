//! Feature-gated actual production FFI fixture; its extra runtime belongs only to loopback servers.

use std::{
    future::Future,
    sync::{Arc, Mutex},
};

use papo_sdk_ui::sdk;
use papo_test_server::{Config, TestServer};
use tokio::runtime::Runtime;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    auth::FfiAuthError,
    client::FfiClient,
    client_config::ffi_client_config,
    error::FfiError,
    identity::FfiAccountId,
    production_proof_hold::FfiProofHold,
    production_proof_seed::{self as seeds, Seed},
    secret::FfiSecretStore,
    session::FfiSession,
};

/// Independent loopback server and account. No raw fixture address is exposed.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiProofServer {
    /// First independently authenticated server.
    Primary,
    /// Second server, unaffected by a barrier installed on the first.
    Secondary,
}
impl FfiProofServer {
    pub(super) fn index(self) -> usize {
        match self {
            Self::Primary => 0,
            Self::Secondary => 1,
        }
    }
}

/// Representative data volume, bounded to keep fixture misuse finite.
#[derive(Clone, Copy, uniffi::Record)]
pub struct FfiProofConfig {
    /// Seeded rows in each of the first two text channels, between 1 and 100,000.
    pub messages_per_channel: u32,
    /// Lightweight member profiles per server, between 1 and 10,000.
    pub members: u32,
    /// Text channels per server, between 2 and 2,000; the voice fixture is separate.
    pub channels: u32,
}

/// Defaults cover substantial history, member lists and channel lists across two accounts.
#[uniffi::export]
#[must_use]
pub fn default_production_proof_config() -> FfiProofConfig {
    FfiProofConfig {
        messages_per_channel: 2_000,
        members: 512,
        channels: 128,
    }
}

struct Owner {
    runtime: Runtime,
    servers: [Arc<TestServer>; 2],
}

/// Real SDK profile, loopback protocol and generated handles for JVM/instrumentation consumers.
/// The constructor, reopen and shutdown run on an external IO worker. Foreign credential
/// callbacks are supplied by the consumer, so proof consumers exercise the generated callback ABI.
#[derive(uniffi::Object)]
pub struct FfiProductionProof {
    owner: Mutex<Option<Owner>>,
    client: Mutex<Option<Arc<FfiClient>>>,
    lifecycle: Mutex<()>,
    auth: tokio::sync::Mutex<()>,
    store: Arc<dyn FfiSecretStore>,
    pub(super) clock: Arc<crate::production_proof_clock::ProofClock>,
    profile: tempfile::TempDir,
    server_ids: [sdk::ServerId; 2],
    registered_users: [String; 2],
    seeds: [Seed; 2],
    accounts: Mutex<[Option<FfiAccountId>; 2]>,
    tracker: TaskTracker,
    cancelled: CancellationToken,
}

impl FfiProductionProof {
    pub(super) fn seed(&self, server: FfiProofServer) -> &Seed {
        &self.seeds[server.index()]
    }

    pub(super) fn registered_user(&self, server: FfiProofServer) -> &str {
        &self.registered_users[server.index()]
    }

    pub(super) async fn with_server<T, F, Fut>(
        &self,
        server: FfiProofServer,
        work: F,
    ) -> Result<T, FfiError>
    where
        T: Send + 'static,
        F: FnOnce(Arc<TestServer>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, FfiError>> + Send + 'static,
    {
        let task = {
            let owner = self
                .owner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let owner = owner.as_ref().ok_or(FfiError::Closed)?;
            if self.cancelled.is_cancelled() {
                return Err(FfiError::Closed);
            }
            let server = owner.servers[server.index()].clone();
            let cancelled = self.cancelled.clone();
            self.tracker.spawn_on(
                async move {
                    tokio::select! {
                        biased;
                        () = cancelled.cancelled() => Err(FfiError::Closed),
                        result = work(server) => result,
                    }
                },
                owner.runtime.handle(),
            )
        };
        task.await.map_err(|_| FfiError::Executor)?
    }

    pub(super) fn make_hold(
        &self,
        hold: papo_test_server::RestHold,
    ) -> Result<Arc<FfiProofHold>, FfiError> {
        let owner = self
            .owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let owner = owner.as_ref().ok_or(FfiError::Closed)?;
        if self.cancelled.is_cancelled() {
            return Err(FfiError::Closed);
        }
        Ok(FfiProofHold::new(
            hold,
            owner.runtime.handle(),
            &self.tracker,
            self.cancelled.clone(),
        ))
    }

    fn config(clock: Arc<crate::production_proof_clock::ProofClock>) -> sdk::ClientConfig {
        sdk::ClientConfig {
            clock,
            insecure_loopback: true,
            media_engine: Some(Arc::new(sdk::FakeMediaFactory::default())),
            ..sdk::ClientConfig::default()
        }
    }

    async fn login_fresh(&self, server: FfiProofServer) -> Result<Arc<FfiSession>, FfiError> {
        let session = self
            .client()?
            .auth(&self.server_ids[server.index()].to_string())?
            .login(seeds::USERNAME.into(), seeds::PASSWORD.into(), 0)
            .await
            .map_err(auth_error)?;
        self.accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[server.index()] =
            Some(session.inner.account().into());
        Ok(session)
    }
}

#[uniffi::export]
impl FfiProductionProof {
    /// Creates private loopback state without logging credentials, server addresses or payloads.
    /// `directory` is an existing host-owned absolute cache directory, including on Android.
    /// # Errors
    /// Returns invalid configuration, fixture startup/IO failures, or SDK startup failures.
    #[uniffi::constructor]
    pub fn open(
        directory: String,
        config: FfiProofConfig,
        store: Arc<dyn FfiSecretStore>,
    ) -> Result<Arc<Self>, FfiError> {
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(FfiError::RuntimeContext);
        }
        if !std::path::Path::new(&directory).is_absolute()
            || !(1..=100_000).contains(&config.messages_per_channel)
            || !(1..=10_000).contains(&config.members)
            || !(2..=2_000).contains(&config.channels)
        {
            return Err(FfiError::InvalidInput);
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|_| FfiError::Executor)?;
        let (servers, seeds) = runtime.block_on(async {
            let first = TestServer::start(Config::default())
                .await
                .map_err(seeds::failure)?;
            let second = TestServer::start(Config::default())
                .await
                .map_err(seeds::failure)?;
            let first_seed = seeds::seed(&first, &config).await?;
            let second_seed = seeds::seed(&second, &config).await?;
            Ok::<_, FfiError>((
                [Arc::new(first), Arc::new(second)],
                [first_seed, second_seed],
            ))
        })?;
        let profile = tempfile::tempdir_in(directory).map_err(|_| FfiError::Unavailable)?;
        let clock = crate::production_proof_clock::ProofClock::new();
        let client = FfiClient::open_native(
            ffi_client_config(profile.path().to_string_lossy().into_owned()),
            store.clone(),
            Self::config(clock.clone()),
        )?;
        let (server_ids, registered_users) = runtime.block_on(async {
            let mut ids = Vec::new();
            let mut users = Vec::new();
            for server in &servers {
                let id = client
                    .handle
                    .add_server(&server.base_url(), sdk::UnixMicros(0))
                    .await?
                    .id;
                let registration = client
                    .auth(&id.to_string())?
                    .register(seeds::USERNAME.into(), seeds::PASSWORD.into())
                    .await
                    .map_err(auth_error)?;
                ids.push(id);
                users.push(registration.id.ok_or(FfiError::InvalidInput)?);
            }
            Ok::<_, FfiError>((
                ids.try_into().map_err(|_| FfiError::InvalidInput)?,
                users.try_into().map_err(|_| FfiError::InvalidInput)?,
            ))
        })?;
        Ok(Arc::new(Self {
            owner: Mutex::new(Some(Owner { runtime, servers })),
            client: Mutex::new(Some(client)),
            lifecycle: Mutex::new(()),
            auth: tokio::sync::Mutex::new(()),
            store,
            clock,
            profile,
            server_ids,
            registered_users,
            seeds,
            accounts: Mutex::new([None, None]),
            tracker: TaskTracker::new(),
            cancelled: CancellationToken::new(),
        }))
    }

    /// Returns the actual production client; no test projection is substituted.
    /// # Errors
    /// Returns `Closed` if reopening failed after releasing the prior client.
    pub fn client(&self) -> Result<Arc<FfiClient>, FfiError> {
        self.client
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .ok_or(FfiError::Closed)
    }

    /// Signs in once, or returns the current exact session for this fixture account.
    /// # Errors
    /// Preserves the real authentication/session failure without retaining credentials.
    pub async fn login(&self, server: FfiProofServer) -> Result<Arc<FfiSession>, FfiError> {
        let _serial = self.auth.lock().await;
        let account = self
            .accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[server.index()]
        .clone();
        if let Some(account) = account
            && let Ok(session) = self.client()?.session(account)
        {
            return Ok(session);
        }
        self.login_fresh(server).await
    }

    /// Removes the previous incarnation before signing the same account in again.
    /// # Errors
    /// Preserves SDK removal, credential and authentication failures.
    pub async fn replace_account(
        &self,
        server: FfiProofServer,
    ) -> Result<Arc<FfiSession>, FfiError> {
        let _serial = self.auth.lock().await;
        let account = self
            .accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[server.index()]
        .clone();
        if let Some(account) = account {
            self.client()?.remove_account(account).await?;
        }
        self.login_fresh(server).await
    }

    /// Waits for the original session's current generation to publish Online; consumer
    /// watchdogs bound failed test runs. An earlier generation's last Online value is stale.
    /// Online is transport readiness; projection consumers still apply their initial snapshots
    /// and subsequent changes instead of assuming all account resources have arrived.
    /// # Errors
    /// Returns `Closed` when the session or fixture retires.
    pub async fn wait_online(&self, session: Arc<FfiSession>) -> Result<(), FfiError> {
        let mut connection = session.inner.subscribe_connection();
        loop {
            if session.inner.is_closed() {
                return Err(FfiError::Closed);
            }
            let current = *connection.borrow_and_update();
            if current.state == sdk::ConnectionState::Online
                && current.generation == session.inner.generation()
            {
                return Ok(());
            }
            tokio::select! {
                () = self.cancelled.cancelled() => return Err(FfiError::Closed),
                result = connection.changed() => result.map_err(|_| FfiError::Closed)?,
            }
        }
    }

    /// Stable fixture text-channel identities in creation order.
    pub fn channel_ids(&self, server: FfiProofServer) -> Vec<String> {
        self.seed(server).channels.clone()
    }
    /// Exact ascending IDs initially seeded in text channel zero or one.
    /// # Errors
    /// Returns `InvalidInput` for another channel index.
    pub fn message_ids(
        &self,
        server: FfiProofServer,
        channel: u32,
    ) -> Result<Vec<String>, FfiError> {
        self.seed(server)
            .messages
            .get(channel as usize)
            .cloned()
            .ok_or(FfiError::InvalidInput)
    }
    /// Voice channel usable with the test-only native media factory on this real SDK client.
    pub fn voice_channel(&self, server: FfiProofServer) -> String {
        self.seed(server).voice.clone()
    }

    /// Opens the same durable profile after the prior client was explicitly shut down and all
    /// foreign capabilities were released. A leaked profile lease returns the real SDK error.
    /// # Errors
    /// Returns lifecycle contention, a live prior client, or the real SDK reopen failure.
    pub fn reopen_client(&self) -> Result<Arc<FfiClient>, FfiError> {
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(FfiError::RuntimeContext);
        }
        let _serial = self.lifecycle.try_lock().map_err(|_| FfiError::Busy)?;
        if self.cancelled.is_cancelled() {
            return Err(FfiError::Closed);
        }
        let mut current = self
            .client
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if current.as_ref().is_some_and(|client| !client.is_closed()) {
            return Err(FfiError::InvalidInput);
        }
        current.take();
        let client = FfiClient::open_native(
            ffi_client_config(self.profile.path().to_string_lossy().into_owned()),
            self.store.clone(),
            Self::config(self.clock.clone()),
        )?;
        *current = Some(client.clone());
        Ok(client)
    }

    /// Drains the SDK and fixture tasks on an external worker. Generated child objects remain
    /// the consumer's responsibility to close; their old session capabilities are invalidated.
    /// # Errors
    /// Returns lifecycle contention, a runtime-context violation or a real drain failure.
    pub fn shutdown(&self) -> Result<(), FfiError> {
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(FfiError::RuntimeContext);
        }
        let _serial = self.lifecycle.try_lock().map_err(|_| FfiError::Busy)?;
        if let Ok(client) = self.client()
            && !client.is_closed()
        {
            client.shutdown()?;
        }
        self.cancelled.cancel();
        self.tracker.close();
        let owner = self
            .owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(owner) = owner {
            owner.runtime.block_on(self.tracker.wait());
            for server in owner.servers {
                let server = Arc::try_unwrap(server).map_err(|_| FfiError::Busy)?;
                owner
                    .runtime
                    .block_on(server.shutdown())
                    .map_err(seeds::failure)?;
            }
        }
        Ok(())
    }
}

impl Drop for FfiProductionProof {
    fn drop(&mut self) {
        self.cancelled.cancel();
        if let Some(owner) = self
            .owner
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            drop(owner.servers);
            owner.runtime.shutdown_background();
        }
    }
}

fn auth_error(error: FfiAuthError) -> FfiError {
    match error {
        FfiAuthError::Failed { reason, .. } => reason,
    }
}
