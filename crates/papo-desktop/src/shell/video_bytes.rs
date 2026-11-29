//! A video's bytes as the SDK streams them (`MediaService::stream`), for a pipeline's source: read
//! by ranges on GStreamer's thread, waiting on the SDK's runtime, so a video plays while it
//! downloads and is never held whole in memory. Opening and the download are the SDK's; playing
//! is `playback`'s.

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
