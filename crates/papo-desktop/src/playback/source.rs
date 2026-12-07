//! Encoded bytes as a pipeline's source: an `appsrc` reading from a [`ByteSource`] wherever the
//! pipeline seeks, so a container with its index at the end plays without a file. The bytes
//! come from the SDK (a buffer in memory, or a video it streams by ranges); this only reads
//! them.

use std::sync::{Arc, Mutex, PoisonError};

use gstreamer as gst;
use gstreamer_app as gst_app;

/// The most one read hands the pipeline when it states no length.
const CHUNK_BYTES: u64 = 64 * 1024;

/// Encoded bytes a pipeline reads by ranges.
pub(crate) trait ByteSource: Send + Sync + 'static {
    /// The length in bytes, when known: without one the pipeline reads straight through and
    /// cannot seek.
    fn length_bytes(&self) -> Option<u64>;

    /// `[offset, offset + length)`, cut at the end (empty past it); none when it can't be read.
    /// Blocking: GStreamer calls it on its streaming thread.
    fn read(&self, offset: u64, length: u64) -> Option<Vec<u8>>;

    /// Reads for one pipeline. Stopping its consumer interrupts a pending SDK range read.
    fn read_until_stopped(
        &self,
        offset: u64,
        length: u64,
        stopped: &tokio_util::sync::CancellationToken,
    ) -> Option<Vec<u8>> {
        if stopped.is_cancelled() {
            return None;
        }
        self.read(offset, length)
    }
}

/// One player can stop its SDK range wait while a poster or a second player keeps reading.
pub(super) struct PipelineSource {
    pub(super) bytes: Arc<dyn ByteSource>,
    pub(super) stopped: tokio_util::sync::CancellationToken,
}

impl ByteSource for PipelineSource {
    fn length_bytes(&self) -> Option<u64> {
        self.bytes.length_bytes()
    }

    fn read(&self, offset: u64, length: u64) -> Option<Vec<u8>> {
        self.bytes.read_until_stopped(offset, length, &self.stopped)
    }
}

/// Bytes held whole in memory.
struct InMemory(Arc<[u8]>);

impl ByteSource for InMemory {
    fn length_bytes(&self) -> Option<u64> {
        Some(self.0.len() as u64)
    }

    fn read(&self, offset: u64, length: u64) -> Option<Vec<u8>> {
        let start = usize::try_from(offset).ok()?.min(self.0.len());
        let end = usize::try_from(offset.saturating_add(length))
            .ok()?
            .min(self.0.len());
        Some(self.0[start..end].to_vec())
    }
}

/// `bytes`, held whole in memory, as a source.
pub(crate) fn in_memory(bytes: Arc<[u8]>) -> Arc<dyn ByteSource> {
    Arc::new(InMemory(bytes))
}

/// A file read where the pipeline asks, never whole: an editor's staged source may be a
/// gigabyte.
struct OnDisk {
    file: std::fs::File,
    length: u64,
}

impl ByteSource for OnDisk {
    fn length_bytes(&self) -> Option<u64> {
        Some(self.length)
    }

    fn read(&self, offset: u64, length: u64) -> Option<Vec<u8>> {
        use std::os::unix::fs::FileExt;
        let end = offset.saturating_add(length).min(self.length);
        let wanted = usize::try_from(end.saturating_sub(offset)).ok()?;
        let mut bytes = vec![0; wanted];
        let mut filled = 0;
        while filled < wanted {
            match self
                .file
                .read_at(&mut bytes[filled..], offset + filled as u64)
            {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        bytes.truncate(filled);
        Some(bytes)
    }
}

/// `file` as a source, read by ranges; `None` when its length can't be read.
pub(crate) fn on_disk(file: std::fs::File) -> Option<Arc<dyn ByteSource>> {
    let length = file.metadata().ok()?.len();
    Some(Arc::new(OnDisk { file, length }))
}

/// An `appsrc` reading `bytes` from wherever the pipeline seeks.
pub(super) fn byte_source(bytes: Arc<dyn ByteSource>) -> gst_app::AppSrc {
    let total = bytes.length_bytes();
    let builder = gst_app::AppSrc::builder().format(gst::Format::Bytes);
    let source = match total {
        Some(total) => builder
            .stream_type(gst_app::AppStreamType::RandomAccess)
            .size(i64::try_from(total).unwrap_or(i64::MAX))
            .build(),
        None => builder.stream_type(gst_app::AppStreamType::Stream).build(),
    };
    let offset = Arc::new(Mutex::new(0_u64));
    let seek_to = Arc::clone(&offset);
    source.set_callbacks(
        gst_app::AppSrcCallbacks::builder()
            .need_data(move |source, length| {
                let mut at = offset.lock().unwrap_or_else(PoisonError::into_inner);
                if total.is_some_and(|total| *at >= total) {
                    let _ = source.end_of_stream();
                    return;
                }
                let wanted = if length == 0 {
                    CHUNK_BYTES
                } else {
                    u64::from(length)
                };
                // Blocks this streaming thread until the bytes are in (a stream downloads them).
                let Some(read) = bytes.read(*at, wanted).filter(|read| !read.is_empty()) else {
                    let _ = source.end_of_stream();
                    return;
                };
                let start = *at;
                *at = start.saturating_add(read.len() as u64);
                drop(at);
                let mut buffer = gst::Buffer::from_mut_slice(read);
                if let Some(buffer) = buffer.get_mut() {
                    buffer.set_offset(start);
                }
                let _ = source.push_buffer(buffer);
            })
            .seek_data(move |_, to| {
                let mut at = seek_to.lock().unwrap_or_else(PoisonError::into_inner);
                *at = total.map_or(to, |total| to.min(total));
                total.is_some()
            })
            .build(),
    );
    source
}
