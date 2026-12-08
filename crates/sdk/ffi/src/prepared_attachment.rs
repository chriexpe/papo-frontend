//! Prepared edits retain SDK work ownership; observers retain only weak references to that work.
use crate::{
    attachment_edit::FfiAttachmentEdit, attachments::FfiStagedAttachment, error::FfiError,
    export_plan::FfiPreparedReport, outgoing_errors::FfiOutgoingError, session::FfiSession,
    staging_error::FfiStagingError, subscription::PullStream,
};
use papo_sdk_ui::sdk;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// Preparation of one original and one SDK edit.
#[derive(uniffi::Object)]
pub struct FfiPreparedAttachment {
    inner: Mutex<Option<sdk::PreparedAttachment>>,
    released: CancellationToken,
}
impl FfiPreparedAttachment {
    pub(crate) fn from_sdk(inner: sdk::PreparedAttachment) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Some(inner)),
            released: CancellationToken::new(),
        })
    }
    pub(crate) fn capture(&self) -> Result<sdk::PreparedAttachment, FfiError> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .ok_or(FfiError::Closed)
    }
}
/// Coherent SDK progress or its terminal result.
#[derive(Clone, uniffi::Enum)]
pub enum FfiPreparationState {
    /// The SDK still owns unfinished preparation work.
    Preparing {
        /// Progress from zero through 1000, as reported by the SDK.
        progress_permille: u16,
    },
    /// Preparation produced a staged result and its measured report when available.
    Ready {
        /// An owned capability retaining the prepared result bytes.
        staged: Arc<FfiStagedAttachment>,
        /// Measured export result; absent when the preparation did not produce an export
        /// report.
        report: Option<FfiPreparedReport>,
    },
    /// Preparation ended without a usable result.
    Failed {
        /// The original typed staging or export failure.
        reason: FfiStagingError,
    },
    /// The foreign owner was released; this observer does not retain work.
    Released,
}
impl FfiPreparationState {
    fn read(value: &sdk::PreparedAttachment) -> Self {
        match value.outcome() {
            None => Self::Preparing {
                progress_permille: value.progress_permille(),
            },
            Some(Ok(staged)) => Self::Ready {
                staged: FfiStagedAttachment::from_sdk(staged),
                report: value.report().map(Into::into),
            },
            Some(Err(reason)) => Self::Failed {
                reason: reason.into(),
            },
        }
    }
    fn terminal(&self) -> bool {
        !matches!(self, Self::Preparing { .. })
    }
}
#[uniffi::export]
impl FfiPreparedAttachment {
    /// Process-local preparation identity for the owning composer tile.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn id(&self) -> Result<String, FfiError> {
        Ok(self.capture()?.id().to_string())
    }
    /// Uses the SDK byte-equivalence test; renaming can retain a preparation, a new cut cannot.
    /// # Errors
    /// Returns a closed source/preparation or invalid edit representation.
    pub fn is_for(
        &self,
        source: &Arc<FfiStagedAttachment>,
        edit: FfiAttachmentEdit,
    ) -> Result<bool, FfiError> {
        Ok(self
            .capture()?
            .is_for(&source.capture()?, &edit.try_into()?))
    }
    /// Coherent current native progress or terminal result, including the measured report.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn state(&self) -> Result<FfiPreparationState, FfiError> {
        Ok(FfiPreparationState::read(&self.capture()?))
    }
    /// Resolves without acquiring an extra native work lifetime.
    /// # Errors
    /// Preserves staging/export failures or boundary `Closed` after release.
    pub async fn wait(&self) -> Result<Arc<FfiStagedAttachment>, FfiStagingError> {
        let ended = self.capture()?.ended();
        tokio::select! {
            biased;
            () = self.released.cancelled() => return Err(FfiError::Closed.into()),
            () = ended => {}
        }
        self.capture()?
            .outcome()
            .unwrap_or(Err(sdk::StagingFailure::Cancelled))
            .map(FfiStagedAttachment::from_sdk)
            .map_err(Into::into)
    }
    /// A pull observer owns no preparation pin; dropping/releasing the tile can still cancel.
    /// # Errors
    /// Returns `Closed` when the preparation was already released.
    pub fn subscribe(self: Arc<Self>) -> Result<Arc<FfiPreparationSubscription>, FfiError> {
        let steps = self.capture()?.steps();
        let weak = Arc::downgrade(&self);
        let released = self.released.clone();
        let stream = futures_util::stream::unfold(
            (steps, true, false, weak, released),
            |(mut steps, initial, ended, weak, released)| async move {
                if ended {
                    return None;
                }
                if !initial {
                    tokio::select! { biased;
                        () = released.cancelled() => {},
                        _ = steps.next() => {},
                    }
                }
                let state = weak
                    .upgrade()
                    .and_then(|owner| owner.capture().ok())
                    .map_or(FfiPreparationState::Released, |native| {
                        FfiPreparationState::read(&native)
                    });
                let terminal = state.terminal();
                Some((state, (steps, false, terminal, weak, released)))
            },
        );
        Ok(Arc::new(FfiPreparationSubscription {
            stream: PullStream::new(stream),
        }))
    }
    /// Releases this preparation owner. SDK messages already admitted retain their own pin.
    pub fn release(&self) {
        self.released.cancel();
        let held = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(held);
    }
}
impl Drop for FfiPreparedAttachment {
    fn drop(&mut self) {
        self.released.cancel();
    }
}
/// Cancel wakes a pending pull and releases the weak SDK observer.
#[derive(uniffi::Object)]
pub struct FfiPreparationSubscription {
    stream: PullStream<FfiPreparationState>,
}
#[uniffi::export]
impl FfiPreparationSubscription {
    /// Returns the initial image and later progress, ending after one terminal result.
    /// # Errors
    /// Returns `Busy` if another pull is pending; cancellation returns no further state.
    pub async fn next(&self) -> Result<Option<FfiPreparationState>, FfiError> {
        self.stream.next().await
    }
    /// Drops the weak native observation and wakes a pending pull.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiSession {
    /// Starts one SDK preparation of a captured source and exact edit.
    /// # Errors
    /// Preserves account/source/edit admission errors; work failures appear on the handle.
    pub fn prepare_attachment(
        &self,
        source: &Arc<FfiStagedAttachment>,
        edit: FfiAttachmentEdit,
    ) -> Result<Arc<FfiPreparedAttachment>, FfiOutgoingError> {
        Ok(FfiPreparedAttachment::from_sdk(
            self.inner
                .outgoing()
                .prepare_attachment(source.capture()?, edit.try_into()?)?,
        ))
    }
}
