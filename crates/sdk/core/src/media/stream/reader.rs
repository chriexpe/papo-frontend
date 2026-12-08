//! Reads only coverage already admitted by a stream. Network cancellation and cache promotion
//! stay with the download; a detached file reader never retains the client or its profile lock.
//! After the owning runtime stops, each local read pays for one short-lived thread. At most two
//! such file operations run process-wide, including when their awaiting callers are cancelled.

use super::{MediaError, Shared, staging};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::{Semaphore, oneshot};

static DETACHED_READS: Semaphore = Semaphore::const_new(2);

pub(super) struct FileReader {
    executor: tokio::runtime::Handle,
    /// A cancelled foreign future cannot start another detached read before this file operation ends.
    detached: Arc<Semaphore>,
}

impl FileReader {
    pub(super) fn new() -> Self {
        Self {
            executor: tokio::runtime::Handle::current(),
            detached: Arc::new(Semaphore::new(1)),
        }
    }

    pub(super) async fn read(
        &self,
        shared: &Arc<Shared>,
        path: PathBuf,
        offset: u64,
        end: u64,
    ) -> Result<Vec<u8>, MediaError> {
        let task = {
            let shared = Arc::clone(shared);
            let path = path.clone();
            self.executor
                .spawn_blocking(move || read_written(&shared, &path, offset, end))
        };
        match task.await {
            Ok(result) => return result,
            Err(stopped) if stopped.is_cancelled() => {}
            Err(_) => return Err(MediaError::TaskStopped),
        }

        // Runtime shutdown cancels a blocking job that has not started. Written bytes still
        // belong to the admitted file capability: only this local read may outlive the runtime.
        // The short-lived worker needs no Tokio runtime and leaves no idle thread behind.
        let permit = Arc::clone(&self.detached)
            .acquire_owned()
            .await
            .map_err(|_| MediaError::TaskStopped)?;
        let capacity = DETACHED_READS
            .acquire()
            .await
            .map_err(|_| MediaError::TaskStopped)?;
        let shared = Arc::clone(shared);
        let (reply, completed) = oneshot::channel();
        let _worker = std::thread::Builder::new()
            .name("papo-media-read".into())
            .spawn(move || {
                let _permit = permit;
                let _capacity = capacity;
                if reply.is_closed() {
                    return;
                }
                let result = read_written(&shared, &path, offset, end);
                // Delivery releases the file before the caller can drop the last stream. Capacity
                // stays with this worker through delivery, including a cancelled awaiting future.
                drop(shared);
                let _ = reply.send(result);
            })
            .map_err(|_| MediaError::TaskStopped)?;
        completed.await.map_err(|_| MediaError::TaskStopped)?
    }
}

/// A promotion may have moved the file after the reader selected its path.
fn read_written(
    shared: &Shared,
    path: &Path,
    offset: u64,
    end: u64,
) -> Result<Vec<u8>, MediaError> {
    match staging::read_at(path, offset, end) {
        Err(MediaError::Unavailable) => {
            let moved = shared.lock().path.clone();
            staging::read_at(&moved, offset, end)
        }
        read => read,
    }
}
