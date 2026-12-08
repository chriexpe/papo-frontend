//! Fixture barriers hold server responses without holding a foreign callback or SDK worker.

use std::sync::Arc;

use papo_test_server::RestHold;
use tokio::sync::watch;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::error::FfiError;

/// A one-request loopback barrier. Drop/release always lets the server request finish.
#[derive(uniffi::Object)]
pub struct FfiProofHold {
    started: watch::Receiver<Result<bool, FfiError>>,
    release: CancellationToken,
}

impl FfiProofHold {
    pub(super) fn new(
        mut hold: RestHold,
        runtime: &tokio::runtime::Handle,
        tracker: &TaskTracker,
        shutdown: CancellationToken,
    ) -> Arc<Self> {
        let (published, started) = watch::channel(Ok(false));
        let release = CancellationToken::new();
        let released = release.clone();
        tracker.spawn_on(
            async move {
                let result = tokio::select! {
                    biased;
                    () = shutdown.cancelled() => Err(FfiError::Closed),
                    () = released.cancelled() => Err(FfiError::Cancelled),
                    result = hold.wait_started() => result.map_err(|_| FfiError::Unavailable),
                };
                let reached = result.is_ok();
                // The old observation is replaced, not a second completion result to handle.
                let _previous = published.send_replace(result.map(|()| true));
                if reached {
                    tokio::select! {
                        () = shutdown.cancelled() => (),
                        () = released.cancelled() => (),
                    }
                }
                hold.release();
            },
            runtime,
        );
        Arc::new(Self { started, release })
    }
}

#[uniffi::export]
impl FfiProofHold {
    /// Waits for request admission; no clock-based sleep is needed to order the test.
    ///
    /// # Errors
    /// Returns `Closed` if the fixture stops, `Cancelled` if this barrier was released before the
    /// request arrived, or `Unavailable` when the real loopback barrier could not observe admission.
    pub async fn wait_started(&self) -> Result<(), FfiError> {
        let mut state = self.started.clone();
        loop {
            if state.borrow_and_update().clone()? {
                return Ok(());
            }
            state.changed().await.map_err(|_| FfiError::Closed)?;
        }
    }

    /// Releases exactly the request owned by this barrier.
    pub fn release(&self) {
        self.release.cancel();
    }
}

impl Drop for FfiProofHold {
    fn drop(&mut self) {
        self.release.cancel();
    }
}
