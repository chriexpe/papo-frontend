//! Loopback fixture using the real typed boundary and exact SDK sessions; never production bindings.
use crate::{
    client::FfiClient,
    client_config::ffi_client_config,
    secret::{FfiSecretKey, FfiSecretRead, FfiSecretStore, FfiSecretStoreError, SecretBytes},
    session::FfiSession,
};
use papo_sdk_ui::sdk;
use papo_test_server::{Config, TestServer};
use std::{
    collections::BTreeMap,
    error::Error,
    future::Future,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::runtime::Runtime;

/// Test failures retain their original typed cause for the harness assertion output.
pub(crate) type TestResult<T = ()> = Result<T, Box<dyn Error>>;
type SecretIdentity = (String, String, u64);
#[derive(Default)]
/// In-memory fixture credentials keyed by the complete SDK-allocated account and generation.
pub(crate) struct MemorySecrets(Mutex<BTreeMap<SecretIdentity, SecretBytes>>);
fn identity(key: FfiSecretKey) -> SecretIdentity {
    (key.account.server_id, key.account.user_id, key.generation)
}
#[async_trait::async_trait]
impl FfiSecretStore for MemorySecrets {
    async fn read(&self, key: FfiSecretKey) -> Result<FfiSecretRead, FfiSecretStoreError> {
        Ok(FfiSecretRead {
            value: self
                .0
                .lock()
                .expect("secret store")
                .get(&identity(key))
                .cloned(),
            settled: true,
        })
    }
    async fn write(
        &self,
        key: FfiSecretKey,
        value: SecretBytes,
    ) -> Result<(), FfiSecretStoreError> {
        self.0
            .lock()
            .expect("secret store")
            .insert(identity(key), value);
        Ok(())
    }
    async fn delete(&self, key: FfiSecretKey) -> Result<(), FfiSecretStoreError> {
        self.0.lock().expect("secret store").remove(&identity(key));
        Ok(())
    }
}
/// Disposable loopback backend and real SDK profile, with a watchdog runtime for test driving.
pub(crate) struct Harness {
    pub client: Arc<FfiClient>,
    pub server_id: sdk::ServerId,
    server: Option<TestServer>,
    runtime: Runtime,
    _profile: tempfile::TempDir,
}
impl Harness {
    /// Starts the actual SDK client with supplied native test ports and an isolated loopback server.
    ///
    /// # Errors
    /// Preserves server/runtime creation, temporary-profile, client startup and registry failures.
    pub fn open(mut native: sdk::ClientConfig) -> TestResult<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let server = runtime.block_on(TestServer::start(Config::default()))?;
        let profile = tempfile::tempdir()?;
        native.insecure_loopback = true;
        let client = FfiClient::open_native(
            ffi_client_config(profile.path().to_string_lossy().into_owned()),
            Arc::new(MemorySecrets::default()),
            native,
        )?;
        let server_id = runtime
            .block_on(
                client
                    .handle
                    .add_server(&server.base_url(), sdk::UnixMicros(0)),
            )?
            .id;
        Ok(Self {
            client,
            server_id,
            server: Some(server),
            runtime,
            _profile: profile,
        })
    }
    /// Returns the harness's live backend while the owner has not begun teardown.
    pub fn server(&self) -> &TestServer {
        self.server.as_ref().expect("server open")
    }
    /// Drives a fixture operation under a 15-second watchdog without replacing its result.
    ///
    /// # Errors
    /// Returns the watchdog deadline failure; the operation's own result remains nested and typed.
    pub fn run<F: Future>(&self, work: F) -> TestResult<F::Output> {
        Ok(self
            .runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(15), work).await })?)
    }
    /// Registers/signs in a fixture account and waits for its real gateway transport to become online.
    ///
    /// # Errors
    /// Preserves the watchdog, actual auth/credential/session failure or connection-watch closure.
    pub fn login(&self, username: &str) -> TestResult<Arc<FfiSession>> {
        self.run(async {
            let auth = self.client.auth(&self.server_id.to_string())?;
            auth.register(username.to_owned(), "Aabcdefghijklmnop!".to_owned())
                .await?;
            let session = auth
                .login(username.to_owned(), "Aabcdefghijklmnop!".to_owned(), 0)
                .await?;
            let mut connection = session.inner.subscribe_connection();
            loop {
                let state = connection.borrow_and_update().state;
                if state == sdk::ConnectionState::Online {
                    break;
                }
                connection.changed().await?;
            }
            Ok(session)
        })?
    }
    /// Creates a real voice channel and waits for this exact session's resource publication.
    ///
    /// # Errors
    /// Preserves the watchdog, backend creation/identity failure or resource-watch closure.
    pub fn channel(&self, session: &FfiSession) -> TestResult<String> {
        self.run(async {
            let channel = self
                .server()
                .create_voice_channel("ffi-call")
                .await?
                .id
                .ok_or("channel id")?;
            let id = channel.parse()?;
            let mut resources = session.inner.subscribe_resources();
            loop {
                if resources.borrow_and_update().channels.get(id).is_some() {
                    return Ok(channel);
                }
                resources.changed().await?;
            }
        })?
    }
}
impl Drop for Harness {
    fn drop(&mut self) {
        let _ = self.client.shutdown();
        if let Some(server) = self.server.take() {
            let _ = self.runtime.block_on(server.shutdown());
        }
    }
}
