//! Bounded encoded reads of an admitted staged file; no second preview cache or filesystem grant.
use crate::{
    attachments::FfiStagedAttachment, error::FfiError, io_error::FfiIoFailure,
    outgoing_errors::FfiOutgoingError, session::FfiSession,
};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    sync::{Arc, Mutex},
};

/// A pinned immutable staged source admitted by the SDK. Run reads on the host's I/O dispatcher.
#[derive(uniffi::Object)]
pub struct FfiStagedReader {
    inner: Mutex<Option<(File, papo_sdk_ui::sdk::StagedAttachment)>>,
}
#[uniffi::export]
impl FfiStagedReader {
    /// Reads at most 256 KiB of encoded data. Media decoders should use the native capability.
    /// # Errors
    /// Returns boundary `Busy`, `Closed` or `InvalidInput`, or the source I/O category.
    pub fn read(&self, offset_bytes: u64, length_bytes: u32) -> Result<Vec<u8>, FfiOutgoingError> {
        if length_bytes > 256 * 1024 {
            return Err(FfiError::InvalidInput.into());
        }
        let mut held = self.inner.try_lock().map_err(|_| FfiError::Busy)?;
        let (file, _pin) = held.as_mut().ok_or(FfiError::Closed)?;
        file.seek(SeekFrom::Start(offset_bytes))
            .map_err(|error| source_error(&error))?;
        let mut bytes = vec![0; length_bytes as usize];
        let mut read = 0;
        while read < bytes.len() {
            match file.read(&mut bytes[read..]) {
                Ok(0) => break,
                Ok(count) => read += count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(source_error(&error)),
            }
        }
        bytes.truncate(read);
        Ok(bytes)
    }
    /// Drops this file descriptor and staging pin after any already-entered bounded read.
    pub fn release(&self) {
        let held = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(held);
    }
}
fn source_error(error: &std::io::Error) -> FfiOutgoingError {
    FfiOutgoingError::Source {
        kind: FfiIoFailure::from(error.kind()),
    }
}
#[uniffi::export]
impl FfiSession {
    /// Opens an immutable SDK staging capability with its owning account authority.
    /// # Errors
    /// Preserves SDK source/account/lifecycle failures, or `Closed` for a released handle.
    pub async fn open_staged(
        &self,
        source: Arc<FfiStagedAttachment>,
    ) -> Result<Arc<FfiStagedReader>, FfiOutgoingError> {
        let staged = source.capture()?;
        let file = self.inner.outgoing().open_staged(&staged).await?;
        Ok(Arc::new(FfiStagedReader {
            inner: Mutex::new(Some((file, staged))),
        }))
    }
}
