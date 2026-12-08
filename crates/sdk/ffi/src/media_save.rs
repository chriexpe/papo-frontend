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
    Folder { folder: String, name: String },
    File { path: String },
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
    Gone,
    Unreachable,
    TooLarge,
    Destination { kind: FfiIoFailure },
    Cancelled,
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
    Saving {
        saved_bytes: u64,
        total_bytes: Option<u64>,
    },
    Saved {
        path: String,
    },
    Failed {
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
    pub fn state(&self) -> Result<FfiSaveState, FfiError> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(inner.as_ref().ok_or(FfiError::Closed)?.state().into())
    }
    pub fn subscribe(&self) -> Result<Arc<FfiSaveSubscription>, FfiError> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(Arc::new(FfiSaveSubscription {
            stream: Watch::new(inner.as_ref().ok_or(FfiError::Closed)?.subscribe()),
        }))
    }
    pub fn cancel(&self) {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(inner) = inner.as_ref() {
            inner.cancel();
        }
    }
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
pub struct FfiSaveSubscription {
    stream: Watch<sdk::SaveState>,
}
#[uniffi::export]
impl FfiSaveSubscription {
    pub async fn next(&self) -> Result<Option<FfiSaveState>, FfiError> {
        Ok(self.stream.next().await?.map(Into::into))
    }
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiSession {
    pub fn save_attachment(
        &self,
        id: String,
        target: FfiSaveTarget,
    ) -> Result<Arc<FfiMediaSave>, FfiError> {
        self.ensure_open()?;
        Ok(FfiMediaSave::from_sdk(
            self.inner
                .media()
                .save_attachment(parse_uuid(&id)?, target.into()),
        ))
    }
    pub fn save_embed_image(
        &self,
        id: String,
        revision: String,
        target: FfiSaveTarget,
    ) -> Result<Arc<FfiMediaSave>, FfiError> {
        self.ensure_open()?;
        Ok(FfiMediaSave::from_sdk(self.inner.media().save_embed_image(
            parse_uuid(&id)?,
            revision,
            target.into(),
        )))
    }
}
