//! SDK-owned save jobs and weak progress observers. Platform-selected filesystem targets only.
use crate::{
    error::FfiError, identity::parse_uuid, io_error::FfiIoFailure, session::FfiSession,
    subscription::Watch,
};
use papo_sdk_ui::sdk;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// A filesystem destination already selected by the host's save dialog.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiSaveTarget {
    /// Save under a host-selected directory and the requested filename.
    Folder {
        /// Host-selected destination directory path.
        folder: String,
        /// Requested filename, subject to the SDK safe-name and collision policy.
        name: String,
    },
    /// Save to one exact host-selected filesystem path.
    File {
        /// Exact filesystem destination already selected by the host.
        path: String,
    },
}
impl From<FfiSaveTarget> for sdk::SaveTarget {
    fn from(v: FfiSaveTarget) -> Self {
        match v {
            FfiSaveTarget::Folder { folder, name } => Self::Folder {
                folder: PathBuf::from(folder),
                name,
            },
            FfiSaveTarget::File { path } => Self::File(PathBuf::from(path)),
        }
    }
}
/// Terminal failure, preserving destination I/O categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSaveFailure {
    /// The authorized source is no longer available.
    Gone,
    /// The source could not be reached through the SDK transport.
    Unreachable,
    /// The source exceeds the SDK save-size limit.
    TooLarge,
    /// Writing the selected destination failed.
    Destination {
        /// Portable destination I/O category without path disclosure.
        kind: FfiIoFailure,
    },
    /// The save was cancelled before publishing a complete file.
    Cancelled,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::SaveFailure> for FfiSaveFailure {
    fn from(v: sdk::SaveFailure) -> Self {
        match v {
            sdk::SaveFailure::Gone => Self::Gone,
            sdk::SaveFailure::Unreachable => Self::Unreachable,
            sdk::SaveFailure::TooLarge => Self::TooLarge,
            sdk::SaveFailure::Cancelled => Self::Cancelled,
            sdk::SaveFailure::Destination(kind) => Self::Destination { kind: kind.into() },
            _ => Self::Unrecognized,
        }
    }
}
/// Durable save progress or its terminal result.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiSaveState {
    /// Encoded bytes are being copied to the destination.
    Saving {
        /// Number of encoded bytes successfully written so far.
        saved_bytes: u64,
        /// Expected encoded length in bytes when known.
        total_bytes: Option<u64>,
    },
    /// The SDK completed and published the saved file.
    Saved {
        /// Completed host-selected destination path.
        path: String,
    },
    /// The job ended without a completed saved file.
    Failed {
        /// Typed terminal source, destination or cancellation failure.
        reason: FfiSaveFailure,
    },
}
impl From<sdk::SaveState> for FfiSaveState {
    fn from(v: sdk::SaveState) -> Self {
        match v {
            sdk::SaveState::Saving(p) => Self::Saving {
                saved_bytes: p.saved_bytes,
                total_bytes: p.total_bytes,
            },
            sdk::SaveState::Saved(path) => Self::Saved {
                path: path.to_string_lossy().into_owned(),
            },
            sdk::SaveState::Failed(reason) => Self::Failed {
                reason: reason.into(),
            },
        }
    }
}
/// Explicit save ownership. An observation alone never keeps the save running.
#[derive(uniffi::Object)]
pub struct FfiMediaSave {
    inner: Mutex<Option<sdk::MediaSave>>,
}
impl FfiMediaSave {
    fn from_sdk(inner: sdk::MediaSave) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Some(inner)),
        })
    }
}
#[uniffi::export]
impl FfiMediaSave {
    /// Read the current SDK progress or terminal result.
    ///
    /// # Errors
    /// Returns closed after this foreign job owner is released.
    pub fn state(&self) -> Result<FfiSaveState, FfiError> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(inner.as_ref().ok_or(FfiError::Closed)?.state().into())
    }
    /// Observe an atomic current state and later updates without retaining the save job.
    ///
    /// # Errors
    /// Returns closed after this foreign job owner is released.
    pub fn subscribe(&self) -> Result<Arc<FfiSaveSubscription>, FfiError> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(Arc::new(FfiSaveSubscription {
            stream: Watch::new(inner.as_ref().ok_or(FfiError::Closed)?.subscribe()),
        }))
    }
    /// Request SDK cancellation; observe a terminal state before treating the job as complete.
    pub fn cancel(&self) {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(inner) = inner.as_ref() {
            inner.cancel();
        }
    }
    /// Drop this job owner; releasing the last native owner cancels an unfinished save.
    pub fn release(&self) {
        let held = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(held);
    }
}
#[derive(uniffi::Object)]
/// Weak save-state observer with explicit cancellation and single-pull admission.
pub struct FfiSaveSubscription {
    stream: Watch<sdk::SaveState>,
}
#[uniffi::export]
impl FfiSaveSubscription {
    /// Return the initial save image and then changed state; absent means closed.
    ///
    /// # Errors
    /// Returns busy if another pull is pending; cancelling the observer does not cancel the
    /// job.
    pub async fn next(&self) -> Result<Option<FfiSaveState>, FfiError> {
        Ok(self.stream.next().await?.map(Into::into))
    }
    /// Release this weak observation and wake any pending pull.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiSession {
    /// Start an SDK save job for an attachment and an already selected host destination.
    ///
    /// # Errors
    /// Returns closed for a retired session or invalid input for an invalid attachment UUID;
    /// job failures appear on its state.
    pub fn save_attachment(
        &self,
        id: &str,
        target: FfiSaveTarget,
    ) -> Result<Arc<FfiMediaSave>, FfiError> {
        self.ensure_open()?;
        Ok(FfiMediaSave::from_sdk(
            self.inner
                .media()
                .save_attachment(parse_uuid(id)?, target.into()),
        ))
    }
    /// Start an SDK save job for the exact backend embed-image revision.
    ///
    /// # Errors
    /// Returns closed for a retired session or invalid input for an invalid embed UUID; job
    /// failures appear on its state.
    pub fn save_embed_image(
        &self,
        id: &str,
        revision: String,
        target: FfiSaveTarget,
    ) -> Result<Arc<FfiMediaSave>, FfiError> {
        self.ensure_open()?;
        Ok(FfiMediaSave::from_sdk(self.inner.media().save_embed_image(
            parse_uuid(id)?,
            revision,
            target.into(),
        )))
    }
}
