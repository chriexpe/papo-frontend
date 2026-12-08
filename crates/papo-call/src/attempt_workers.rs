//! Coordinates the blocking engine and capture workers of one SDK attempt. An interrupted
//! native disposal cannot attest release, even after every task has returned.

use crate::diagnostics;
use papo_sdk::{CallAttemptId, MediaFatalError, MediaReport, MediaReportKind, MediaReportSink};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::{sync::watch, task::JoinHandle};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

#[derive(Clone)]
pub(crate) struct AttemptWorkers {
    captures: TaskTracker,
    stop: CancellationToken,
    failure: watch::Sender<Option<MediaFatalError>>,
    release_unknown: Arc<AtomicBool>,
}

impl AttemptWorkers {
    pub(crate) fn new(stop: CancellationToken) -> Self {
        Self {
            captures: TaskTracker::new(),
            stop,
            failure: watch::channel(None).0,
            release_unknown: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(crate) fn stopping(&self) -> bool {
        self.stop.is_cancelled()
    }

    pub(crate) fn fail(&self, error: MediaFatalError) {
        self.failure.send_if_modified(|first| {
            if first.is_some() {
                return false;
            }
            *first = Some(error);
            true
        });
        self.stop.cancel();
    }

    pub(crate) fn release_unconfirmed(&self) {
        self.release_unknown.store(true, Ordering::Release);
        self.fail(MediaFatalError::Internal);
    }

    /// Opens or disposes a capture off-loop. Successful return includes dropping every local
    /// capture and host handle. An unwind can interrupt either side of that ownership transfer.
    pub(crate) fn spawn_blocking(&self, operation: impl FnOnce() + Send + 'static) {
        let workers = self.clone();
        self.captures.spawn_blocking(move || {
            if catch_unwind(AssertUnwindSafe(operation)).is_err() {
                workers.release_unconfirmed();
            }
        });
    }

    pub(crate) async fn supervise(
        self,
        worker: JoinHandle<bool>,
        attempt: CallAttemptId,
        reports: MediaReportSink,
    ) {
        let mut failure = self.failure.subscribe();
        let joined = async move {
            let drained = worker.await.unwrap_or_else(|_| {
                self.release_unconfirmed();
                false
            });
            // Only the engine submits children. Its exit seals the complete set.
            self.captures.close();
            self.captures.wait().await;
            drained && !self.release_unknown.load(Ordering::Acquire)
        };
        let report_failure = async {
            let error = failure
                .wait_for(Option::is_some)
                .await
                .ok()
                .and_then(|error| *error);
            if let Some(error) = error {
                diagnostics::fatal(error);
                let _ = reports
                    .send(MediaReport {
                        attempt,
                        kind: MediaReportKind::Fatal(error),
                    })
                    .await;
            }
        };
        // A fatal report can end the SDK call even while an owned opener or disposer is blocked.
        // On normal completion the last failure sender drops when the worker set exits.
        let (drained, ()) = tokio::join!(joined, report_failure);
        if drained {
            let _ = reports
                .send(MediaReport {
                    attempt,
                    kind: MediaReportKind::Drained,
                })
                .await;
        }
    }
}

#[cfg(test)]
impl Default for AttemptWorkers {
    fn default() -> Self {
        Self::new(CancellationToken::new())
    }
}
