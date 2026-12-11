//! Durable owned GIF metadata and selection; the existing media CAS owns bytes and outgoing owns sends.

mod account_record;
mod acquisition;
mod persistence;
mod references;
mod saved_sources;
mod selection;
#[cfg(test)]
mod tests;

use crate::{AccountId, ClientError, MediaSource, StorageError, Uuid};
use serde::{Deserialize, Serialize};
use std::{future::Future, sync::Arc};

pub(crate) use persistence::{load_origin, protected, remove_account_batch, remove_account_refs};
pub(crate) use references::{confirm, release_owner, retain_owner, trim_recents};

/// Maximum explicitly retained owned GIF favorites per account. Full libraries refuse additions.
pub const MAX_OWNED_GIF_FAVORITES: usize = 128;

fn check_size(size_bytes: u64) -> Result<(), OwnedGifError> {
    if size_bytes == 0 || size_bytes > crate::MAX_ATTACHMENT_BYTES {
        return Err(OwnedGifError::TooLarge);
    }
    Ok(())
}

/// A complete backend representation eligible to become an owned GIF after validation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnedGifSource {
    /// An uploaded attachment original, authorized by its message channel.
    Attachment(Uuid),
    /// A backend-relayed embed image at one exact revision.
    EmbedImage {
        /// Backend embed identity.
        embed: Uuid,
        /// Exact fetched/created revision supplied by the backend.
        revision: String,
    },
}

impl OwnedGifSource {
    fn media(self) -> Result<MediaSource, OwnedGifError> {
        Ok(match self {
            Self::Attachment(id) if !id.is_nil() => MediaSource::Attachment(id),
            Self::EmbedImage { embed, revision }
                if !embed.is_nil() && !revision.is_empty() && revision.len() <= 256 =>
            {
                MediaSource::EmbedImage { embed, revision }
            }
            _ => return Err(OwnedGifError::InvalidInput),
        })
    }
}

/// Account-scoped owned GIF metadata. Its identity grants access only through that account's service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedGif {
    /// SDK identity, independent of the original message and never a local content digest.
    pub id: Uuid,
    /// Saved display title; it is not a path or source authority.
    pub title: String,
    /// Encoded file length in bytes, at most [`crate::MAX_ATTACHMENT_BYTES`].
    pub size_bytes: u64,
    /// Validated GIF canvas width in pixels.
    pub width: u32,
    /// Validated GIF canvas height in pixels.
    pub height: u32,
    /// Whether the encoded GIF contains more than one frame.
    pub animated: bool,
}

/// A confirmed recent selection, preserving provider and locally owned identities separately.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecentGif {
    /// Original provider metadata; selecting it creates an ordinary link message.
    Provider(super::Gif),
    /// Account-owned encoded GIF; selecting it creates an ordinary attachment.
    Owned(OwnedGif),
}

/// Acquisition, durable ownership or ordinary attachment selection failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum OwnedGifError {
    /// Invalid source identity, revision or title.
    #[error("invalid owned GIF input")]
    InvalidInput,
    /// No retained GIF with this identity belongs to the account.
    #[error("owned GIF unavailable")]
    Unavailable,
    /// The acquired representation is not a supported complete GIF.
    #[error("unsupported owned GIF representation")]
    Unsupported,
    /// The acquired GIF exceeds the existing attachment ceiling.
    #[error("owned GIF exceeds the attachment limit")]
    TooLarge,
    /// The account already holds the maximum number of owned favorites.
    #[error("owned GIF favorite limit reached")]
    FavoriteLimit,
    /// Existing ordinary profile allocation cannot retain the additional favorite.
    #[error("owned GIF profile capacity exhausted")]
    Capacity {
        /// Existing ordinary profile ceiling, in bytes.
        budget_bytes: u64,
        /// Measured ordinary allocation after permitted reclamation, in bytes.
        allocated_bytes: u64,
    },
    /// The caller canceled before durable admission.
    #[error("owned GIF acquisition canceled")]
    Cancelled,
    /// GIF structure or image headers could not be validated.
    #[error(transparent)]
    Image(#[from] crate::ImageError),
    /// Account-authorized media acquisition or immutable file access failed.
    #[error(transparent)]
    Media(#[from] crate::MediaError),
    /// Physical allocation could not be measured or reclaimed.
    #[error(transparent)]
    Disk(#[from] crate::DiskError),
    /// Durable reference persistence or filesystem publication failed.
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// Selection could not create its ordinary outgoing attachment.
    #[error(transparent)]
    Outgoing(#[from] crate::OutgoingError),
    /// The account or client was revoked or its connection changed during acquisition.
    #[error(transparent)]
    Session(#[from] ClientError),
}

impl From<rusqlite::Error> for OwnedGifError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.into())
    }
}

impl From<crate::storage_worker::WorkerError> for OwnedGifError {
    fn from(error: crate::storage_worker::WorkerError) -> Self {
        Self::Storage(error.into())
    }
}

/// Private provenance travels with the original attachment, never with a caller-supplied URL.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Origin {
    #[serde(with = "account_record")]
    pub(crate) account: AccountId,
    pub(crate) gif: OwnedGif,
    pub(crate) digest: [u8; 32],
    #[serde(skip)]
    pub(crate) pin: Option<Arc<crate::media::OwnedMediaPin>>,
    /// A live capture belongs to the session that admitted it, even when the media store
    /// survives account removal and the same user signs in again. Durable values omit this
    /// token and must resolve an existing reference through their current session.
    #[serde(skip)]
    pub(crate) captured_session: Option<tokio_util::sync::CancellationToken>,
    /// The message sources this GIF was saved from, the most recent last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) sources: Vec<saved_sources::SavedSource>,
}

impl Origin {
    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.account == other.account && self.gif == other.gif && self.digest == other.digest
    }
}

/// Polls on the existing SDK runtime and retires an old account's waiter promptly. Already
/// admitted FULL writes remain owned by the writer; blocking work keeps its own resource pins.
async fn run<T: Send + 'static>(
    session: &crate::Session,
    work: impl Future<Output = Result<T, OwnedGifError>> + Send + 'static,
) -> Result<T, OwnedGifError> {
    let closed = session.inner.root.clone();
    session
        .client
        .dispatch(async move {
            Ok(tokio::select! {
                biased;
                () = closed.cancelled() => Err(ClientError::Closed.into()),
                result = work => result,
            })
        })
        .await?
}
