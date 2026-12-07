//! One runtime and profile owner; durable locking, recovery and shutdown remain Storage's responsibility.

use crate::{
    Backoff, ClientError, ClientHandle, DataRoot, Jitter, Registry, RegistrySnapshot,
    RuntimeJitter, Storage, StorageConfig, StorageShutdown,
    removal::RemovalJobs,
    secret::{SecretStore, SecretStoreBoundary},
    session_pool::SessionPool,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    runtime::{Builder, Runtime},
    sync::watch,
};
use tokio_util::task::TaskTracker;

/// Limits for the one runtime and every account's bounded asynchronous calls.
#[derive(Clone)]
pub struct ClientConfig {
    /// Worker count shared by every session; default two.
    pub worker_threads: usize,
    /// Deadline per credential host call; default thirty seconds.
    pub credential_timeout: Duration,
    /// Deadline per REST request or gateway handshake; default thirty seconds.
    pub request_timeout: Duration,
    /// Durable/shared storage configuration.
    pub storage: StorageConfig,
    /// Per-account warm idle-history limits; active capabilities are accounted separately.
    pub history: crate::HistoryBudget,
    /// Optional external GIF provider key. Never persisted or shared with Papo transport.
    pub giphy: Option<crate::GiphyConfig>,
    /// Global physical allocation ceiling, including protected durable bytes.
    pub disk: crate::DiskBudget,
    /// Capped retry delay configuration.
    pub backoff: Backoff,
    /// Injectable jitter; tests use deterministic implementations.
    pub jitter: Arc<dyn Jitter>,
    /// The wall clock session renewal schedules by; tests inject a controlled one.
    pub clock: Arc<dyn crate::WallClock>,
    /// Call control timeouts and voice FIFO bounds.
    pub call: crate::CallConfig,
    /// Optional platform-supplied call media engine factory (injected by desktop/Android bootstrap).
    /// Accounts without one can still watch voice rooms; joining returns `CallError::MediaUnavailable`.
    pub media_engine: Option<Arc<dyn crate::MediaEngineFactory>>,
    /// Optional platform-supplied voice recorder (injected by the desktop or Android bootstrap).
    /// Without one, `record_voice` returns `RecordingError::Unavailable`.
    pub voice_recorder: Option<Arc<dyn crate::VoiceRecorder>>,
    /// Optional platform-supplied media exporter (`FFmpeg` on the desktop): trims and resizes
    /// video, and trims M4A. Without one, those edits fail with [`crate::ExportError::Unavailable`];
    /// everything else the SDK does in Rust still works.
    pub media_exporter: Option<Arc<dyn crate::MediaExporter>>,
    /// Permit Secure cookies over literal HTTP loopback only, for integration proofs.
    pub insecure_loopback: bool,
    /// Test-only deterministic interruption points; production builds have no dispatch hook.
    #[cfg(feature = "test-support")]
    pub outgoing_probe: Option<Arc<dyn crate::OutgoingDispatchProbe>>,
}
impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            worker_threads: 2,
            credential_timeout: Duration::from_secs(30),
            request_timeout: Duration::from_secs(30),
            storage: StorageConfig::default(),
            history: crate::HistoryBudget::default(),
            giphy: None,
            disk: crate::DiskBudget::default(),
            backoff: Backoff::default(),
            jitter: Arc::new(RuntimeJitter::default()),
            clock: Arc::new(crate::SystemClock),
            call: crate::CallConfig::default(),
            media_engine: None,
            voice_recorder: None,
            media_exporter: None,
            insecure_loopback: false,
            #[cfg(feature = "test-support")]
            outgoing_probe: None,
        }
    }
}

pub(crate) struct ClientInner {
    pub runtime: tokio::runtime::Handle,
    pub registry: Registry,
    pub caches: crate::AccountCaches,
    pub removals: RemovalJobs,
    pub secrets: Arc<SecretStoreBoundary>,
    pub pool: Arc<SessionPool>,
    pub tasks: TaskTracker,
    pub mutation: tokio::sync::Mutex<()>,
    pub registry_tx: Mutex<Option<watch::Sender<Arc<RegistrySnapshot>>>>,
    pub registry_rx: watch::Receiver<Arc<RegistrySnapshot>>,
    pub config: ClientConfig,
    /// Copies and transforms that callers wait for (enqueue, edits, reads of staged files).
    pub outgoing_files: Arc<tokio::sync::Semaphore>,
    /// Staging copies of caller sources (`stage_attachment`, `begin_staging`): their own slots, so
    /// a slow source never holds up work done under the queue's serial lock.
    pub outgoing_staging: Arc<tokio::sync::Semaphore>,
    pub outgoing_collection: Arc<tokio::sync::Semaphore>,
    /// The one heavy export (`MediaExporter`) the client runs at a time, across accounts, so
    /// re-encoding never competes with itself for the CPU.
    pub outgoing_export: Arc<tokio::sync::Semaphore>,
    /// Bytes of oversized sources and export scratch space this client is still writing,
    /// beyond what is already on disk ([`crate::outgoing`]'s source budget).
    pub outgoing_source_reserved: Arc<std::sync::atomic::AtomicU64>,
    pub media: crate::media::MediaStore,
    pub push: crate::notifications::push::PushState,
    pub background: crate::background::BackgroundState,
    pub disk_serial: tokio::sync::Mutex<()>,
    pub disk_status: tokio::sync::watch::Sender<crate::DiskStatus>,
    pub call_lease: Arc<crate::calls::ClientCallLease>,
    /// The one voice recording the client runs at a time.
    pub voice_recording: crate::outgoing::RecordingSlot,
}

/// External-thread owner of one Tokio runtime and session 4's storage owner.
/// Call `shutdown` explicitly to receive the persistence report and join every thread.
/// Drop outside Tokio also joins; Drop inside Tokio hands cleanup to an external reaper.
pub struct Client {
    pub(crate) handle: ClientHandle,
    storage: Option<Storage>,
    runtime: Option<Runtime>,
}
impl Client {
    /// Locks the profile and resumes removals before restoring any account session.
    /// Never reads legacy-client files. Credentials are supplied only by the host capability.
    /// Returns after local profile recovery and registry publication. Saved accounts verify
    /// independently on owned workers. Use [`ClientHandle::account_auth`] for authentication
    /// status and [`ClientHandle::subscribe_session_changes`] for private-session readiness.
    /// # Errors
    /// Returns `RuntimeContext` before creating a runtime, `ProfileInUse` for a second
    /// owner, configuration errors, or typed durable storage failures.
    pub fn open(
        root: DataRoot,
        store: Arc<dyn SecretStore>,
        config: ClientConfig,
    ) -> Result<Self, ClientError> {
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(ClientError::RuntimeContext);
        }
        config.backoff.validate()?;
        if config.worker_threads == 0
            || config.credential_timeout.is_zero()
            || config.request_timeout.is_zero()
            || config.disk.maintenance_interval.is_zero()
            || config.call.join_timeout.is_zero()
            || config.call.drain_timeout.is_zero()
            || config.call.command_queue_capacity == 0
        {
            return Err(ClientError::Configuration);
        }
        let runtime = Builder::new_multi_thread()
            .worker_threads(config.worker_threads)
            .enable_all()
            .thread_name("papo-sdk")
            .build()
            .map_err(|_| ClientError::Executor)?;
        let pool = SessionPool::new();
        let secrets = Arc::new(SecretStoreBoundary::new(store, config.credential_timeout));
        let storage = Storage::open_deferred(
            root,
            &runtime,
            Arc::clone(&secrets),
            pool.clone(),
            config.storage.clone(),
        )?;
        let caches = storage.account_caches();
        pool.set_caches(caches.clone());
        let media = crate::media::MediaStore::new(&storage)?;
        pool.set_media(media.clone());
        let (tx, rx) = watch::channel(Arc::new(RegistrySnapshot::default()));
        let handle = ClientHandle {
            inner: Arc::new(ClientInner {
                runtime: runtime.handle().clone(),
                registry: storage.registry(),
                caches,
                media,
                push: crate::notifications::push::PushState::default(),
                background: crate::background::BackgroundState::default(),
                disk_serial: tokio::sync::Mutex::new(()),
                disk_status: tokio::sync::watch::channel(crate::DiskStatus::Unmeasured).0,
                removals: storage.removals(),
                secrets,
                pool,
                tasks: TaskTracker::new(),
                mutation: tokio::sync::Mutex::new(()),
                registry_tx: Mutex::new(Some(tx)),
                registry_rx: rx,
                config,
                outgoing_files: Arc::new(tokio::sync::Semaphore::new(2)),
                outgoing_staging: Arc::new(tokio::sync::Semaphore::new(2)),
                outgoing_collection: Arc::new(tokio::sync::Semaphore::new(1)),
                outgoing_export: Arc::new(tokio::sync::Semaphore::new(1)),
                outgoing_source_reserved: Arc::new(std::sync::atomic::AtomicU64::new(0)),
                call_lease: Arc::new(crate::calls::ClientCallLease::default()),
                voice_recording: crate::outgoing::RecordingSlot::default(),
            }),
        };
        let mut client = Self {
            handle,
            storage: Some(storage),
            runtime: Some(runtime),
        };
        let startup = client
            .runtime
            .as_ref()
            .ok_or(ClientError::Closed)?
            .block_on(async {
                client.handle.inner.removals.resume().await?;
                client.handle.inner.publish_registry().await?;
                client.handle.restore_accounts().await
            });
        if let Err(error) = startup {
            let _ = client.shutdown();
            return Err(error);
        }
        crate::disk_budget::start(client.handle.clone());
        Ok(client)
    }
    /// Returns async services; they schedule work only on this client's runtime.
    #[must_use]
    pub fn handle(&self) -> ClientHandle {
        self.handle.clone()
    }
    /// Drives an async service/example from an external thread on the one owned runtime.
    /// # Errors
    /// Returns `RuntimeContext` inside Tokio or `Closed` after shutdown.
    pub fn block_on<F: std::future::Future>(&self, future: F) -> Result<F::Output, ClientError> {
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(ClientError::RuntimeContext);
        }
        Ok(self
            .runtime
            .as_ref()
            .ok_or(ClientError::Closed)?
            .block_on(future))
    }
    /// Cancels admission and session work, then delegates drain/runtime stop/thread join to Storage.
    /// # Errors
    /// Rejects calls inside any Tokio runtime without changing ownership; otherwise
    /// returns storage lifecycle failures. Accepted-but-unpersisted writes are in the report.
    pub fn shutdown(&mut self) -> Result<StorageShutdown, ClientError> {
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(ClientError::RuntimeContext);
        }
        self.handle.inner.pool.root.cancel();
        self.handle.inner.tasks.close();
        if let Some(runtime) = self.runtime.as_ref() {
            runtime.block_on(async {
                self.handle.inner.pool.stop_all().await;
                self.handle.inner.tasks.wait().await;
            });
        }
        self.handle
            .inner
            .registry_tx
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        self.handle.inner.call_lease.close_status();
        Ok(self
            .storage
            .as_mut()
            .ok_or(ClientError::Closed)?
            .shutdown(&mut self.runtime)?)
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        if self.runtime.is_none() {
            return;
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            // A tracked task may own Client: joining here would wait for that same task.
            self.handle.inner.pool.root.cancel();
            self.handle.inner.tasks.close();
            self.handle
                .inner
                .registry_tx
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            self.handle.inner.call_lease.close_status();
            let exit = Arc::new(Mutex::new(Some((self.runtime.take(), self.storage.take()))));
            let pending = Arc::clone(&exit);
            let handle = self.handle.clone();
            let reaper = std::thread::Builder::new()
                .name("papo-exit".into())
                .spawn(move || {
                    if let Some((mut runtime, mut storage)) = pending
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take()
                    {
                        if let Some(runtime) = runtime.as_ref() {
                            runtime.block_on(async {
                                handle.inner.pool.stop_all().await;
                                handle.inner.tasks.wait().await;
                            });
                        }
                        if let Some(storage) = storage.as_mut() {
                            let _ = storage.shutdown(&mut runtime);
                        }
                    }
                });
            if reaper.is_err()
                && let Some((runtime, _storage)) = exit
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take()
            {
                // Resource exhaustion cannot justify dropping Runtime on its own worker.
                if let Some(runtime) = runtime {
                    runtime.shutdown_background();
                }
            }
        } else {
            let _ = self.shutdown();
        }
    }
}
