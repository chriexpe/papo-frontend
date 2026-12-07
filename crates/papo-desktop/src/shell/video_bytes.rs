//! A video's bytes as the SDK streams them (`MediaService::stream`), for a pipeline's source: read
//! by ranges on GStreamer's thread, waiting on the SDK's runtime, so a video plays while it
//! downloads and is never held whole in memory. Opening and the download are the SDK's; playing
//! is `playback`'s. A sample's clip comes from the showroom's bundled bytes instead.

use std::sync::Arc;

use papo_sdk::{AccountId, ClientHandle, MediaSource};

use crate::playback::ByteSource;

/// A stream and the runtime its reads wait on.
struct Streamed {
    stream: papo_sdk::MediaStream,
    runtime: tokio::runtime::Handle,
}

impl ByteSource for Streamed {
    fn length_bytes(&self) -> Option<u64> {
        self.stream.total_bytes()
    }

    fn read_until_stopped(
        &self,
        offset: u64,
        length: u64,
        stopped: &tokio_util::sync::CancellationToken,
    ) -> Option<Vec<u8>> {
        let length = usize::try_from(length).ok()?;
        self.runtime.block_on(async {
            tokio::select! {
                biased;
                () = stopped.cancelled() => None,
                bytes = self.stream.read(offset, length) => bytes.ok(),
            }
        })
    }

    fn read(&self, offset: u64, length: u64) -> Option<Vec<u8>> {
        let length = usize::try_from(length).ok()?;
        self.runtime
            .block_on(self.stream.read(offset, length))
            .inspect_err(|error| log::debug!("a video's bytes were not read: {error}"))
            .ok()
    }
}

/// `source` opened from `account`'s media for reading by ranges. Call it on the SDK's runtime:
/// its reads wait there.
pub(super) async fn streamed(
    client: &ClientHandle,
    account: AccountId,
    source: MediaSource,
) -> Option<Arc<dyn ByteSource>> {
    // A sample's clip is bundled (`crate::showroom`): held whole, a few dozen kilobytes.
    if crate::showroom::is_sample(account) {
        let (MediaSource::Attachment(id) | MediaSource::EmbedVideo(id)) = source else {
            return None;
        };
        return crate::showroom::bytes_of(id)
            .map(|bytes| crate::playback::in_memory(Arc::from(bytes)));
    }
    let session = client.session(account).ok()?;
    let stream = session
        .media()
        .stream(source)
        .await
        .inspect_err(|error| log::debug!("a video was not opened: {error}"))
        .ok()?
        .value;
    Some(Arc::new(Streamed {
        stream,
        runtime: tokio::runtime::Handle::current(),
    }))
}

#[cfg(test)]
mod tests;
