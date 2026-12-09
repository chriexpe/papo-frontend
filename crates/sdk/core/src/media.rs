//! Account-authorized encoded media references and saving attachments to files; rendering,
//! decoding and durable uploads live elsewhere.

mod cached;
mod collection;
mod download;
mod emojis;
mod eviction;
mod files;
mod flights;
mod index;
mod inline_pictures;
mod owned;
mod pins;
#[cfg(test)]
mod race_tests;
mod ranges;
mod refreshes;
mod save;
mod save_names;
mod service;
mod stream;
#[cfg(test)]
mod tests;

use crate::{
    ClientError, DataRoot, StorageError,
    storage_worker::{DatabaseWriter, WorkerError},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::Mutex;

pub use emojis::{EmojiMetadata, EmojiPage};
pub use ranges::MediaRange;
pub use save::{MediaSave, SaveFailure, SaveProgress, SaveState, SaveTarget};
pub use service::MediaService;
pub use stream::MediaStream;
pub(crate) use pins::ReadPin as OwnedMediaPin;

/// An account-mediated remote representation or durably owned GIF.
/// A local digest is deliberately not a retrieval capability.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum MediaSource {
    /// Opaque backend media identifier, distinct from the local SHA-256 digest.
    Blob(String),
    /// A durably retained GIF belonging to this account; it never causes a network fetch.
    OwnedGif(crate::Uuid),
    /// The server's icon. It comes inside the server's metadata, which every connection reads,
    /// so that read keeps it (and removes it when the server has none); it is never downloaded
    /// on its own, so an icon lost here (evicted, damaged, cache cleared) returns with the next
    /// connection. [`MediaService::changes`] says when it changed.
    ServerIcon,
    /// Original attachment, authorized by its message's channel.
    Attachment(crate::Uuid),
    /// Backend-generated attachment thumbnail.
    Thumbnail(crate::Uuid),
    /// Backend-relayed embed video.
    EmbedVideo(crate::Uuid),
    /// The picture the backend downloaded for an embed (a link card's picture or a video's
    /// poster) and relays inside `GET /embeds/{id}`, so showing it never asks the site.
    EmbedImage {
        /// Backend embed UUID.
        embed: crate::Uuid,
        /// The embed's `fetched_at` (else `created_at`) as sent: a refetch keeps the embed's
        /// UUID and may change its picture, so a new revision is a new representation.
        revision: String,
    },
    /// A bounded encoded range of a blob, original attachment or relayed video; partial refs never grant full access.
    Range {
        /// Original representation; nested ranges, avatars and the server icon are refused.
        source: Box<MediaSource>,
        /// First requested byte, inclusive.
        start_bytes: u64,
        /// Last requested byte, inclusive.
        end_bytes: u64,
    },
    /// A person's public avatar: one representation per person, which the SDK keeps fresh (it
    /// answers from disk, refetches once per launch, and takes the picture a profile read
    /// carries). [`MediaService::changes`] says when it changed.
    UserAvatar {
        /// Backend user UUID.
        user: crate::Uuid,
    },
    /// A webhook's public avatar, kept fresh like [`MediaSource::UserAvatar`]. The backend
    /// announces no change to it, so only the launch's refetch finds one.
    WebhookAvatar {
        /// Backend webhook UUID.
        webhook: crate::Uuid,
    },
    /// Anonymous HTTPS media. Never uses the Papo transport or its cookie jar.
    External(String),
    /// Inline emoji image returned by an authenticated backend page.
    Emoji {
        /// Immutable backend emoji UUID.
        id: crate::Uuid,
        /// Exact backend creation timestamp.
        revision: String,
    },
}

/// Encoded bytes and representation metadata; no filesystem path or digest grants are exported.
#[derive(Clone)]
pub struct MediaData {
    /// Encoded bytes owned independently of future eviction.
    pub bytes: Arc<[u8]>,
    /// Backend/provider content type, if present.
    pub content_type: Option<String>,
    /// Validated partial representation boundaries; None denotes a complete object.
    pub range: Option<MediaRange>,
}

/// How many picture changes [`MediaService::changed_sources`] keeps for a receiver behind.
pub(crate) const CHANGED_KEPT: usize = 256;

/// Sanitized media errors; response text, paths, URLs and credentials are excluded. Cloneable:
/// every request that waited on one download gets that download's failure.
#[derive(Clone, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MediaError {
    /// No reference for this account/representation exists locally.
    #[error("media reference unavailable")]
    Unavailable,
    /// Invalid representation, response or stored index row.
    #[error("invalid media data")]
    InvalidData,
    /// Encoded response exceeds the configured per-object limit.
    #[error("media object too large")]
    TooLarge,
    /// Blocking filesystem operation failed.
    #[error("media filesystem operation failed")]
    Filesystem,
    /// Media task stopped unexpectedly.
    #[error("media task stopped")]
    TaskStopped,
    /// Backend media transport failure.
    #[error(transparent)]
    Transport(#[from] papo_api::media::MediaError),
    /// Shared rebuildable storage failure.
    #[error(transparent)]
    Storage(#[from] WorkerError),
    /// Session lifecycle or authentication failure, shared by the requests that waited on it.
    #[error(transparent)]
    Session(Arc<ClientError>),
}

impl From<ClientError> for MediaError {
    fn from(error: ClientError) -> Self {
        Self::Session(Arc::new(error))
    }
}

impl MediaSource {
    /// Whether this picture can read differently under the same key: the server icon and
    /// avatars. [`MediaService::changes`] announces their changes.
    pub(crate) fn changes_in_place(&self) -> bool {
        matches!(
            self,
            MediaSource::ServerIcon
                | MediaSource::UserAvatar { .. }
                | MediaSource::WebhookAvatar { .. }
        )
    }
}

impl MediaError {
    /// Whether this failure is the disk's (a media file or the media index), not the session's,
    /// the network's or shutdown's.
    pub(crate) fn is_disk_fault(&self) -> bool {
        match self {
            Self::Filesystem => true,
            Self::Storage(error) => !matches!(
                error,
                WorkerError::AdmissionClosed
                    | WorkerError::DatabaseClosed
                    | WorkerError::ShutdownDeadline
            ),
            _ => false,
        }
    }
}

/// Reports `error` as a media disk fault when it is one; other failures pass without a word.
pub(crate) fn report_disk_fault(client: &crate::ClientHandle, error: &MediaError) {
    if error.is_disk_fault() {
        client
            .inner
            .disk_status
            .send_replace(crate::DiskStatus::Fault(crate::DiskFault::Media));
    }
}

impl From<rusqlite::Error> for MediaError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.into())
    }
}
impl From<StorageError> for MediaError {
    fn from(_: StorageError) -> Self {
        Self::Filesystem
    }
}

/// Store-wide file/index exclusion. Network requests never hold this gate.
#[derive(Clone)]
pub(crate) struct MediaStore {
    pub(crate) root: DataRoot,
    pub(crate) writer: DatabaseWriter,
    registry: crate::Registry,
    gate: Arc<Mutex<()>>,
    lease: Arc<crate::data_root::ProfileLease>,
    fetches: Arc<tokio::sync::Semaphore>,
    owned_acquisitions: Arc<tokio::sync::Semaphore>,
    flights: flights::Flights,
    refreshes: refreshes::Refreshes,
    reads: Arc<tokio::sync::Semaphore>,
    #[cfg(test)]
    read_probe: Arc<std::sync::Mutex<Option<files::ReadProbe>>>,
    pins: pins::ReadPins,
    /// Content files checked against their digest this launch, as they were then.
    verified: stream::Verified,
    collection: Arc<std::sync::Mutex<collection::Scan>>,
    /// The credential-free HTTP client for provider media and catalogs, built once so its
    /// connections are reused.
    anonymous: Arc<std::sync::Mutex<Option<reqwest::Client>>>,
}

impl MediaStore {
    pub(crate) fn new(storage: &crate::Storage) -> Result<Self, StorageError> {
        let writer =
            storage.register_rebuildable(storage.root().media_index(), index::initialize)?;
        Ok(Self {
            root: storage.root().clone(),
            writer,
            registry: storage.registry(),
            gate: Arc::default(),
            lease: Arc::clone(&storage.registry().lease),
            fetches: Arc::new(tokio::sync::Semaphore::new(2)),
            owned_acquisitions: Arc::new(tokio::sync::Semaphore::new(2)),
            flights: flights::Flights::default(),
            refreshes: refreshes::Refreshes::default(),
            reads: Arc::new(tokio::sync::Semaphore::new(2)),
            #[cfg(test)]
            read_probe: Arc::default(),
            pins: pins::ReadPins::default(),
            verified: stream::Verified::default(),
            collection: Arc::default(),
            anonymous: Arc::default(),
        })
    }

    /// The client for anonymous HTTPS (provider media, the GIF catalog): no cookies, no
    /// redirects, no retries, 30 s per request. One per media store, so each provider host
    /// costs one connection setup, not one per request.
    /// # Errors
    /// Returns invalid data when the TLS backend cannot build a client.
    pub(crate) fn anonymous_client(&self) -> Result<reqwest::Client, MediaError> {
        let mut held = self
            .anonymous
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(client) = held.as_ref() {
            return Ok(client.clone());
        }
        let client = reqwest::Client::builder()
            .retry(reqwest::retry::never())
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|_| MediaError::InvalidData)?;
        *held = Some(client.clone());
        Ok(client)
    }
}
