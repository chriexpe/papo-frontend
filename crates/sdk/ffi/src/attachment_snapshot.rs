//! Immutable SDK attachment snapshots retain their original staging pin and preparation report.
//! Foreign presentation can inspect sources; only the SDK decides whether an edited snapshot
//! remains admissible. Rebuilding a pending attachment would discard the already-applied edit.

use std::sync::{Arc, Mutex};

use papo_sdk_ui::sdk;

use crate::{
    attachments::{FfiPendingAttachment, FfiStagedAttachment},
    error::FfiError,
};

/// An original SDK attachment, including private preparation provenance.
#[derive(uniffi::Object)]
pub struct FfiAttachmentSnapshot {
    inner: Mutex<Option<sdk::OutgoingAttachment>>,
}

impl FfiAttachmentSnapshot {
    pub(crate) fn from_sdk(inner: sdk::OutgoingAttachment) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Some(inner)),
        })
    }

    pub(crate) fn capture(&self) -> Result<sdk::OutgoingAttachment, FfiError> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .ok_or(FfiError::Closed)
    }
}

#[uniffi::export]
impl FfiAttachmentSnapshot {
    /// The staged original, when available, for SDK inspection or native preview.
    ///
    /// # Errors
    /// Returns closed after this snapshot was released; absence means this attachment has no
    /// source of that kind.
    pub fn staged(&self) -> Result<Option<Arc<FfiStagedAttachment>>, FfiError> {
        Ok(self
            .capture()?
            .staged()
            .cloned()
            .map(FfiStagedAttachment::from_sdk))
    }

    /// The original weakly-observable pending copy or preparation output.
    ///
    /// # Errors
    /// Returns closed after this snapshot was released; absence means this attachment has no
    /// source of that kind.
    pub fn pending(&self) -> Result<Option<Arc<FfiPendingAttachment>>, FfiError> {
        Ok(self
            .capture()?
            .pending()
            .cloned()
            .map(FfiPendingAttachment::from_sdk))
    }

    /// Releases this foreign snapshot's ownership; admitted SDK operations keep their own pin.
    pub fn release(&self) {
        let held = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(held);
    }
}
