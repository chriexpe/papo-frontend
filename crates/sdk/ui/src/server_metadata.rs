//! Admitted server display facts from the original account's resource watch, without image bytes.

use std::{pin::Pin, sync::Arc};

use futures_util::{Stream, StreamExt, stream};
use papo_sdk::{AccountId, Generation, ResourceSnapshot, ServerRecord, Session};
use tokio::sync::watch;

/// One account's admitted server metadata; cached display facts do not authorize an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerMetadataView {
    /// Account that admitted these facts, independent of current native selection.
    pub account: AccountId,
    /// Connection generation of the resource image, which can predate a reconnect in progress.
    pub generation: Generation,
    /// Original immutable server facts, absent until the SDK has admitted a server record.
    pub server: Option<Arc<ServerRecord>>,
}

/// Atomic server metadata baseline and coalescing changes from the same SDK resource owner.
pub struct ServerMetadataSubscription {
    /// Metadata captured while registering the source receiver.
    pub snapshot: ServerMetadataView,
    /// Changed server facts or source generation; unrelated resource changes stay silent.
    pub stream: Pin<Box<dyn Stream<Item = ServerMetadataView> + Send>>,
}

/// Projects server names, ownership, visibility and counts for an exact account incarnation.
#[derive(Clone)]
pub struct ServerMetadataService {
    session: Session,
}

impl ServerMetadataService {
    /// Uses the existing SDK resource owner; starts no requests or background tasks.
    #[must_use]
    pub fn new(session: Session) -> Self {
        Self { session }
    }

    /// Observes admitted metadata until the original SDK resource watch closes.
    ///
    /// Metadata can remain useful offline. Its original generation stays explicit; consumers
    /// use the separate capability service for current authorization affordances and the media
    /// service's `ServerIcon` source for image data.
    #[must_use]
    pub fn subscribe(&self) -> ServerMetadataSubscription {
        subscribe(self.session.account(), self.session.subscribe_resources())
    }
}

fn project(account: AccountId, image: &ResourceSnapshot) -> ServerMetadataView {
    ServerMetadataView {
        account,
        generation: image.generation,
        server: image.server.clone(),
    }
}

fn subscribe(
    account: AccountId,
    mut source: watch::Receiver<Arc<ResourceSnapshot>>,
) -> ServerMetadataSubscription {
    let snapshot = project(account, &source.borrow_and_update());
    let changes = stream::unfold(
        (source, snapshot.clone()),
        move |(mut source, mut previous)| async move {
            loop {
                source.changed().await.ok()?;
                let value = project(account, &source.borrow_and_update());
                if value != previous {
                    previous = value.clone();
                    return Some((value, (source, previous)));
                }
            }
        },
    );
    ServerMetadataSubscription {
        snapshot,
        stream: Box::pin(changes.fuse()),
    }
}

#[cfg(test)]
mod tests;
