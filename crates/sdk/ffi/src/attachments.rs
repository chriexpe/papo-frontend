//! Non-forgeable staged and pending attachment capabilities, preserving SDK pins and ownership.
pub use crate::prepared_attachment::FfiPreparedAttachment;
use crate::{error::FfiError, identity::FfiAccountId, staging_error::FfiStagingError};
use papo_sdk_ui::sdk;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// An immutable staged file. A displayed digest is never accepted to reconstruct this handle.
#[derive(uniffi::Object)]
pub struct FfiStagedAttachment {
    inner: Mutex<Option<sdk::StagedAttachment>>,
}
impl FfiStagedAttachment {
    pub(crate) fn from_sdk(inner: sdk::StagedAttachment) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Some(inner)),
        })
    }
    pub(crate) fn capture(&self) -> Result<sdk::StagedAttachment, FfiError> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .ok_or(FfiError::Closed)
    }

    /// Native hosts open this exact staged capability through its owning SDK session. No
    /// platform decoder needs a reconstructed digest, another staging copy or a public path.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn native_attachment(&self) -> Result<sdk::StagedAttachment, FfiError> {
        self.capture()
    }
}
#[uniffi::export]
impl FfiStagedAttachment {
    /// Account whose staging ownership admitted this immutable file.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn account(&self) -> Result<FfiAccountId, FfiError> {
        Ok(self.capture()?.account().into())
    }
    /// Encoded size measured by the SDK while staging.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn size_bytes(&self) -> Result<u64, FfiError> {
        Ok(self.capture()?.size_bytes())
    }
    /// A comparison key for presentation; this digest is never an attachment authority.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn digest_hex(&self) -> Result<String, FfiError> {
        Ok(self.capture()?.digest_hex())
    }
    /// Whether the staged source exceeds the send limit and needs an SDK preparation.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn needs_preparation(&self) -> Result<bool, FfiError> {
        Ok(self.capture()?.needs_preparation())
    }
    /// Drops this foreign handle's pin. An admitted message or draft retains its own ownership.
    pub fn release(&self) {
        let held = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(held);
    }
}

/// A pending staging copy. Releasing this wrapper does not cancel an admitted message's copy.
#[derive(uniffi::Object)]
pub struct FfiPendingAttachment {
    inner: Mutex<Option<sdk::PendingAttachment>>,
    released: CancellationToken,
}
impl FfiPendingAttachment {
    pub(crate) fn from_sdk(inner: sdk::PendingAttachment) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Some(inner)),
            released: CancellationToken::new(),
        })
    }
    pub(crate) fn capture(&self) -> Result<sdk::PendingAttachment, FfiError> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .ok_or(FfiError::Closed)
    }
}
/// The once-only result of a pending copy.
#[derive(Clone, uniffi::Enum)]
pub enum FfiStagingOutcome {
    /// The complete source was admitted to staging.
    Ready {
        /// Immutable staged result, with its own ownership pin.
        staged: Arc<FfiStagedAttachment>,
    },
    /// The source or its preparation could not complete.
    Failed {
        /// Typed terminal failure, without provider text or private paths.
        reason: FfiStagingError,
    },
}
impl From<Result<sdk::StagedAttachment, sdk::StagingFailure>> for FfiStagingOutcome {
    fn from(value: Result<sdk::StagedAttachment, sdk::StagingFailure>) -> Self {
        match value {
            Ok(staged) => Self::Ready {
                staged: FfiStagedAttachment::from_sdk(staged),
            },
            Err(reason) => Self::Failed {
                reason: reason.into(),
            },
        }
    }
}
#[uniffi::export]
impl FfiPendingAttachment {
    /// Process-local copy identity for a composer tile; it cannot recreate this capability.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn id(&self) -> Result<String, FfiError> {
        Ok(self.capture()?.id().to_string())
    }
    /// Reads the terminal result; `None` means the native copy is still in progress.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn outcome(&self) -> Result<Option<FfiStagingOutcome>, FfiError> {
        Ok(self.capture()?.outcome().map(Into::into))
    }
    /// Waits through a weak SDK observer: this wait does not keep an abandoned copy alive.
    /// # Errors
    /// Preserves SDK staging failures or boundary `Closed` after this owner is released.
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
    /// Releases this tile's native ownership and wakes its waiters. Admitted messages retain
    /// independent ownership of the same copy, so release never rolls back a durable send.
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
impl Drop for FfiPendingAttachment {
    fn drop(&mut self) {
        self.released.cancel();
    }
}
