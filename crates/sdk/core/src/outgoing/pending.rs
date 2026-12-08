//! An attachment still being copied into staging: a handle returned before the copy ends, so a
//! message can be sent while its file is still preparing. The copy is the ordinary staging copy;
//! this module only runs it in the background and publishes its result.

use super::{ClientError, OutgoingError, OutgoingService, StagedAttachment, Uuid};
use std::{
    io::{ErrorKind, Read},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::watch;
use tokio_util::{sync::CancellationToken, task::task_tracker::TaskTrackerToken};

/// Why a background staging copy ended without a staged file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StagingFailure {
    /// The source passed the 100 MiB attachment limit (1 GiB for a video kept to be trimmed or
    /// fitted).
    TooLarge,
    /// The source could not be read (the file went away, permission, I/O).
    Unreadable(ErrorKind),
    /// Every handle was dropped, or the account or client closed, before the copy finished.
    Cancelled,
    /// The profile has no room in its independent outgoing allowance.
    Budget,
    /// Staging storage failed.
    Storage,
    /// A preparation's edit cannot be applied to this file: one the SDK cannot trim or clean,
    /// or a damaged one ([`OutgoingService::prepare_attachment`]).
    Refused,
    /// A preparation's export (a video's trim or size, an M4A's trim) produced no file: the
    /// exporter is missing, the plan refused the edit, or the export or its result failed
    /// ([`crate::ExportError`]).
    Export(crate::ExportError),
}

static NEXT_PENDING: AtomicU64 = AtomicU64::new(1);

/// Cancellation of one staging copy or its owning account. A blocking source can poll this
/// while waiting for provider bytes, so abandonment never delays account or client shutdown.
#[derive(Clone)]
pub struct StagingStop {
    copy: CancellationToken,
    account: CancellationToken,
}

impl StagingStop {
    /// Whether the source should stop waiting and return an I/O failure.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.copy.is_cancelled() || self.account.is_cancelled()
    }
}

type Outcome = Option<Result<StagedAttachment, StagingFailure>>;

/// Stops the copy once the last handle is gone; nothing else can still want its result.
struct CopyGuard(CancellationToken);

impl Drop for CopyGuard {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// A file being copied into this account's staging. Clone it freely; the copy stops when every
/// clone (and every queued message holding one) is dropped.
#[derive(Clone)]
pub struct PendingAttachment {
    id: Uuid,
    outcome: watch::Receiver<Outcome>,
    _guard: Arc<CopyGuard>,
}

impl std::fmt::Debug for PendingAttachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingAttachment")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl PendingAttachment {
    /// A process-local identity, stable for the copy's life; clients key tray tiles by it.
    #[must_use]
    pub const fn id(&self) -> Uuid {
        self.id
    }

    /// The result once the copy has ended, without waiting.
    #[must_use]
    pub fn outcome(&self) -> Option<Result<StagedAttachment, StagingFailure>> {
        self.outcome.borrow().clone()
    }

    /// Resolves once the copy has ended (or was abandoned), without keeping it alive: a client
    /// redraws on it while only its tile holds the handle.
    pub fn ended(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut outcome = self.outcome.clone();
        async move {
            while outcome.borrow_and_update().is_none() {
                if outcome.changed().await.is_err() {
                    return;
                }
            }
        }
    }

    /// Waits for the copy to end.
    /// # Errors
    /// Returns the typed reason the copy produced no staged file.
    pub async fn staged(&self) -> Result<StagedAttachment, StagingFailure> {
        let mut outcome = self.outcome.clone();
        loop {
            if let Some(result) = outcome.borrow_and_update().clone() {
                return result;
            }
            if outcome.changed().await.is_err() {
                return Err(StagingFailure::Cancelled);
            }
        }
    }
}

/// Fails the copy's next read once its token is cancelled, so an abandoned copy stops promptly.
struct Cancellable<R> {
    reader: R,
    token: CancellationToken,
}

impl<R: Read> Read for Cancellable<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.token.is_cancelled() {
            // Not `Interrupted`: the copy loop retries that one.
            return Err(std::io::Error::other("staging abandoned"));
        }
        self.reader.read(buffer)
    }
}

fn failure(error: &OutgoingError, abandoned: bool) -> StagingFailure {
    if abandoned {
        return StagingFailure::Cancelled;
    }
    match error {
        OutgoingError::InvalidInput => StagingFailure::TooLarge,
        OutgoingError::Budget => StagingFailure::Budget,
        OutgoingError::Source(kind)
        | OutgoingError::Media(crate::AvError::Source(kind))
        | OutgoingError::Image(crate::ImageError::Source(kind)) => {
            StagingFailure::Unreadable(*kind)
        }
        OutgoingError::Export(crate::ExportError::Failed(crate::ExportFailure::Stopped)) => {
            StagingFailure::Cancelled
        }
        OutgoingError::Export(export) => StagingFailure::Export(*export),
        OutgoingError::Media(_) | OutgoingError::Image(_) => StagingFailure::Refused,
        OutgoingError::Session(_) => StagingFailure::Cancelled,
        _ => StagingFailure::Storage,
    }
}

impl OutgoingService {
    /// Starts copying an attachment source into staging and returns at once with a handle.
    ///
    /// The copy is [`Self::stage_attachment`]'s, run in the background; the handle can go into a
    /// message ([`super::OutgoingAttachment::from_pending`]) before it ends. The reader is driven
    /// on a blocking worker, with the same caveats as `stage_attachment`.
    /// # Errors
    /// Returns a revoked account or closed client.
    pub fn begin_staging<R>(&self, reader: R) -> Result<PendingAttachment, OutgoingError>
    where
        R: Read + Send + 'static,
    {
        self.begin_staging_with(move |_| reader)
    }

    /// Starts the ordinary staging copy with a source that can observe its cancellation.
    ///
    /// The factory runs during admission; reading runs on the same SDK blocking worker as
    /// [`Self::begin_staging`]. A provider-backed reader should wake periodically while blocked
    /// and inspect [`StagingStop::is_stopped`]. The stop belongs to the copy, so dropping one
    /// handle never interrupts work still held by an admitted outgoing message.
    /// # Errors
    /// Returns a revoked account or closed client.
    pub fn begin_staging_with<R>(
        &self,
        source: impl FnOnce(StagingStop) -> R,
    ) -> Result<PendingAttachment, OutgoingError>
    where
        R: Read + Send + 'static,
    {
        self.check()?;
        let session = self.session.clone();
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let stop = CancellationToken::new();
        let reader = Cancellable {
            reader: source(StagingStop {
                copy: stop.clone(),
                account: session.inner.root.clone(),
            }),
            token: stop.clone(),
        };
        let service = self.clone();
        Ok(self.spawn_pending(token, stop, move |id| async move {
            service.ensure().await?;
            let registry = &service.session.client.inner.registry;
            registry.stage_source(&service.session, reader, id).await
        }))
    }

    /// Runs `work` (given the handle's identity) in the background behind a new handle; `stop`
    /// is cancelled once every handle is dropped, and `work` should stop early when it is. Its
    /// error becomes the handle's [`StagingFailure`].
    pub(super) fn spawn_pending<F>(
        &self,
        token: TaskTrackerToken,
        stop: CancellationToken,
        work: impl FnOnce(Uuid) -> F,
    ) -> PendingAttachment
    where
        F: Future<Output = Result<StagedAttachment, OutgoingError>> + Send + 'static,
    {
        let id = Uuid::from_u64_pair(0, NEXT_PENDING.fetch_add(1, Ordering::Relaxed));
        let (sender, outcome) = watch::channel(None);
        let copy_stop = stop.clone();
        let work = work(id);
        self.session.client.inner.runtime.spawn(async move {
            let _token = token;
            let result = work.await;
            let result = result.map_err(|error| failure(&error, copy_stop.is_cancelled()));
            let _ = sender.send(Some(result));
        });
        PendingAttachment {
            id,
            outcome,
            _guard: Arc::new(CopyGuard(stop)),
        }
    }
}
