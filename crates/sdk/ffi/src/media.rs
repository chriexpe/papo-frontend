//! Encoded media handles with bounded foreign reads. Decoded audio/video never crosses `UniFFI`.
use crate::{
    error::FfiError, media_error::FfiMediaError, media_source::FfiMediaSource, session::FfiSession,
};
use papo_sdk_ui::sdk;
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::Poll,
};
use tokio_util::sync::CancellationToken;

const MAX_READ_BYTES: u32 = 256 * 1024;

/// Actual inclusive byte range returned by the server.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiMediaRange {
    /// First encoded byte included in the response.
    pub start_bytes: u64,
    /// Last encoded byte included, inclusive.
    pub end_bytes: u64,
    /// Whole representation size, when the server supplied it.
    pub total_bytes: Option<u64>,
}
impl From<sdk::MediaRange> for FfiMediaRange {
    fn from(v: sdk::MediaRange) -> Self {
        Self {
            start_bytes: v.start_bytes,
            end_bytes: v.end_bytes,
            total_bytes: v.total_bytes,
        }
    }
}
/// Bounded metadata for a held encoded representation.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiMediaRepresentationInfo {
    /// Account connection generation that admitted this representation.
    pub generation: u64,
    /// Number of encoded bytes held by this object.
    pub length_bytes: u64,
    /// Server-provided MIME type, when known.
    pub content_type: Option<String>,
    /// Actual server range, when this object holds only part of the representation.
    pub range: Option<FfiMediaRange>,
}
/// Native encoded bytes pinned independently of future cache eviction.
#[derive(uniffi::Object)]
pub struct FfiMediaBytes {
    generation: u64,
    inner: Mutex<Option<sdk::MediaData>>,
}
impl FfiMediaBytes {
    fn from_sdk(value: sdk::Generated<sdk::MediaData>) -> Arc<Self> {
        Arc::new(Self {
            generation: value.generation.get(),
            inner: Mutex::new(Some(value.value)),
        })
    }
    /// Retains the exact native encoded representation for host decoders without copying it.
    /// # Errors
    /// Returns `Closed` after the foreign owner released the representation.
    pub fn native_data(&self) -> Result<sdk::MediaData, FfiError> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .ok_or(FfiError::Closed)
    }
}
#[uniffi::export]
impl FfiMediaBytes {
    /// Describes the admitted representation without copying its encoded bytes.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn info(&self) -> Result<FfiMediaRepresentationInfo, FfiError> {
        let value = self.native_data()?;
        Ok(FfiMediaRepresentationInfo {
            generation: self.generation,
            length_bytes: value.bytes.len() as u64,
            content_type: value.content_type,
            range: value.range.map(Into::into),
        })
    }
    /// Reads at most 256 KiB of encoded bytes. Native playback should retain `native_data`.
    /// # Errors
    /// Returns `InvalidInput` for a larger request or `Closed` after release.
    pub fn read(&self, offset_bytes: u64, length_bytes: u32) -> Result<Vec<u8>, FfiError> {
        if length_bytes > MAX_READ_BYTES {
            return Err(FfiError::InvalidInput);
        }
        let value = self.native_data()?;
        let start = usize::try_from(offset_bytes)
            .unwrap_or(usize::MAX)
            .min(value.bytes.len());
        let end = start
            .saturating_add(length_bytes as usize)
            .min(value.bytes.len());
        Ok(value.bytes[start..end].to_vec())
    }
    /// Drops this foreign representation pin; previously captured native owners remain valid.
    pub fn release(&self) {
        let value = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(value);
    }
}

/// One SDK admitted encoded stream. Release wakes a pending foreign read immediately.
#[derive(uniffi::Object)]
pub struct FfiMediaStream {
    generation: u64,
    state: Mutex<StreamState>,
    reading: AtomicBool,
    released: CancellationToken,
}
type MediaRead = Pin<Box<dyn Future<Output = Result<Vec<u8>, sdk::MediaError>> + Send + 'static>>;
struct StreamState {
    native: Option<Arc<sdk::MediaStream>>,
    request: Option<MediaRead>,
}
struct ReadGuard<'a>(&'a FfiMediaStream);
impl Drop for ReadGuard<'_> {
    fn drop(&mut self) {
        let request = self
            .0
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .request
            .take();
        drop(request);
        self.0.reading.store(false, Ordering::Release);
    }
}
impl FfiMediaStream {
    fn from_sdk(value: sdk::Generated<sdk::MediaStream>) -> Arc<Self> {
        Arc::new(Self {
            generation: value.generation.get(),
            state: Mutex::new(StreamState {
                native: Some(Arc::new(value.value)),
                request: None,
            }),
            reading: AtomicBool::new(false),
            released: CancellationToken::new(),
        })
    }
    /// Host playback can keep the exact native stream; no cache path or new grant is invented.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn native_stream(&self) -> Result<Arc<sdk::MediaStream>, FfiError> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .native
            .clone()
            .ok_or(FfiError::Closed)
    }
    async fn await_request(&self) -> Result<Vec<u8>, FfiMediaError> {
        tokio::select! { biased;
            ()=self.released.cancelled()=>Err(FfiError::Closed.into()),
            bytes=futures_util::future::poll_fn(|context| {
                let mut state=self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let Some(request)=state.request.as_mut() else { return Poll::Ready(Err(FfiError::Closed.into())); };
                request.as_mut().poll(context).map(|value|value.map_err(Into::into))
            })=>bytes,
        }
    }
}
#[uniffi::export]
impl FfiMediaStream {
    /// Connection generation that admitted this stream; later reads do not acquire a new grant.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }
    /// Whole encoded length, when known from opening the stream.
    /// # Errors
    /// Returns `Closed` after release.
    pub fn total_bytes(&self) -> Result<Option<u64>, FfiError> {
        Ok(self.native_stream()?.total_bytes())
    }
    /// Pulls one bounded encoded range using the SDK's own executor and admission policy.
    /// # Errors
    /// Preserves SDK transport/storage failures; returns boundary `Busy` for another read,
    /// `InvalidInput` beyond 256 KiB, or `Closed` after release.
    pub async fn read(
        &self,
        offset_bytes: u64,
        length_bytes: u32,
    ) -> Result<Vec<u8>, FfiMediaError> {
        if length_bytes > MAX_READ_BYTES {
            return Err(FfiError::InvalidInput.into());
        }
        self.reading
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| FfiError::Busy)?;
        let _one = ReadGuard(self);
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let native = state.native.clone().ok_or(FfiError::Closed)?;
            state.request = Some(Box::pin(async move {
                native.read(offset_bytes, length_bytes as usize).await
            }));
        }
        self.await_request().await
    }
    /// Drops the native read and stream immediately; a stalled foreign await cannot retain them.
    pub fn release(&self) {
        self.released.cancel();
        let (request, native) = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (state.request.take(), state.native.take())
        };
        // A pending foreign future contains only a borrow of this object. Its native read
        // and download ownership are dropped now, even if Kotlin never polls it again.
        drop(request);
        drop(native);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Context;

    struct HeldRead(Arc<AtomicBool>);
    impl Future for HeldRead {
        type Output = Result<Vec<u8>, sdk::MediaError>;
        fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
            Poll::Pending
        }
    }
    impl Drop for HeldRead {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    #[tokio::test]
    async fn release_drops_the_native_read_before_a_stalled_foreign_future_is_polled_again() {
        let dropped = Arc::new(AtomicBool::new(false));
        let stream = FfiMediaStream {
            generation: 1,
            reading: AtomicBool::new(true),
            released: CancellationToken::new(),
            state: Mutex::new(StreamState {
                native: None,
                request: Some(Box::pin(HeldRead(Arc::clone(&dropped)))),
            }),
        };
        let read = stream.await_request();
        tokio::pin!(read);
        assert!(matches!(futures_util::poll!(&mut read), Poll::Pending));
        stream.release();
        assert!(dropped.load(Ordering::Acquire));
        assert!(matches!(
            read.await,
            Err(FfiMediaError::Boundary {
                reason: FfiError::Closed
            })
        ));
    }
}
impl Drop for FfiMediaStream {
    fn drop(&mut self) {
        self.released.cancel();
    }
}
#[uniffi::export]
impl FfiSession {
    /// Resolves already-held encoded media through this exact account session.
    /// # Errors
    /// Preserves SDK cache availability, authorization, lifecycle and storage failures.
    pub async fn media_cached(
        &self,
        source: FfiMediaSource,
    ) -> Result<Arc<FfiMediaBytes>, FfiMediaError> {
        Ok(FfiMediaBytes::from_sdk(
            self.inner.media().cached(source.try_into()?).await?,
        ))
    }
    /// Resolves a whole representation through SDK cache and network admission.
    /// # Errors
    /// Preserves SDK source validation, transport, size, lifecycle and storage failures.
    pub async fn media_fetch(
        &self,
        source: FfiMediaSource,
    ) -> Result<Arc<FfiMediaBytes>, FfiMediaError> {
        Ok(FfiMediaBytes::from_sdk(
            self.inner.media().fetch(source.try_into()?).await?,
        ))
    }
    /// Opens the SDK range reader for an attachment, blob or embed video.
    /// # Errors
    /// Preserves unsupported-source, authorization, transport, lifecycle and storage failures.
    pub async fn media_stream(
        &self,
        source: FfiMediaSource,
    ) -> Result<Arc<FfiMediaStream>, FfiMediaError> {
        Ok(FfiMediaStream::from_sdk(
            self.inner.media().stream(source.try_into()?).await?,
        ))
    }
    /// Clears this session's SDK cache references according to shared pin policy.
    /// # Errors
    /// Preserves SDK lifecycle and storage failures.
    pub async fn clear_media_cache(&self) -> Result<(), FfiMediaError> {
        Ok(self.inner.media().clear_cache().await?)
    }
    /// Collects unreferenced files after the SDK recovery grace period.
    /// # Errors
    /// Preserves SDK lifecycle and storage failures.
    pub async fn collect_media_orphans(&self) -> Result<(), FfiMediaError> {
        Ok(self.inner.media().collect_orphans().await?)
    }
}
