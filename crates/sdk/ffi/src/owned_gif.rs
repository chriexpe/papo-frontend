//! Typed owned GIF selectors and shared-library operations; no foreign file paths or cache authority.

use crate::{
    identity::parse_uuid, message::FfiMessage, outgoing_payload::FfiOutgoingAttachment,
    owned_gif_error::FfiOwnedGifError, session::FfiSession,
};
use papo_sdk_ui::{self as ui, sdk};

/// A complete authorized representation that the SDK can validate and retain as an owned GIF.
#[derive(Clone, uniffi::Enum)]
pub enum FfiOwnedGifSource {
    /// Original uploaded attachment bytes.
    Attachment {
        /// Exact backend attachment UUID.
        id: String,
    },
    /// Backend-relayed GIF image at one exact revision.
    EmbedImage {
        /// Exact backend embed UUID.
        embed: String,
        /// Exact fetched/created revision string.
        revision: String,
    },
}

impl TryFrom<FfiOwnedGifSource> for sdk::OwnedGifSource {
    type Error = FfiOwnedGifError;
    fn try_from(value: FfiOwnedGifSource) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiOwnedGifSource::Attachment { id } => {
                Self::Attachment(parse_uuid(&id).map_err(|_| FfiOwnedGifError::InvalidInput)?)
            }
            FfiOwnedGifSource::EmbedImage { embed, revision } => Self::EmbedImage {
                embed: parse_uuid(&embed).map_err(|_| FfiOwnedGifError::InvalidInput)?,
                revision,
            },
        })
    }
}

impl From<sdk::OwnedGifSource> for FfiOwnedGifSource {
    fn from(value: sdk::OwnedGifSource) -> Self {
        match value {
            sdk::OwnedGifSource::Attachment(id) => Self::Attachment { id: id.to_string() },
            sdk::OwnedGifSource::EmbedImage { embed, revision } => Self::EmbedImage {
                embed: embed.to_string(),
                revision,
            },
        }
    }
}

/// Immutable owned-GIF metadata; selection and media reads still require the owning session.
#[derive(Clone, uniffi::Record)]
pub struct FfiOwnedGif {
    /// SDK-owned identity, never a path, raw digest or source-message identifier.
    pub id: String,
    /// Saved display title.
    pub title: String,
    /// Encoded byte length, at most 100 MiB.
    pub size_bytes: u64,
    /// Validated GIF canvas width in pixels.
    pub width: u32,
    /// Validated GIF canvas height in pixels.
    pub height: u32,
    /// Whether the original contains multiple frames.
    pub animated: bool,
}

impl From<&sdk::OwnedGif> for FfiOwnedGif {
    fn from(value: &sdk::OwnedGif) -> Self {
        Self {
            id: value.id.to_string(),
            title: value.title.clone(),
            size_bytes: value.size_bytes,
            width: value.width,
            height: value.height,
            animated: value.animated,
        }
    }
}

/// Shared metadata candidate, pending account-mediated acquisition and actual GIF validation.
#[derive(Clone, uniffi::Record)]
pub struct FfiOwnedGifCandidate {
    /// Exact representation identified by shared message interpretation.
    pub source: FfiOwnedGifSource,
    /// Bounded original filename or embed title.
    pub title: String,
}

#[uniffi::export]
impl FfiMessage {
    /// Lists shared uploaded/relayed GIF candidates without granting access or retaining bytes.
    #[must_use]
    pub fn owned_gif_candidates(&self) -> Vec<FfiOwnedGifCandidate> {
        ui::owned_gif_candidates(&self.inner)
            .into_iter()
            .map(|candidate| FfiOwnedGifCandidate {
                source: candidate.source.into(),
                title: candidate.title,
            })
            .collect()
    }
}

#[uniffi::export]
impl FfiSession {
    /// Acquires a complete authorized GIF and acknowledges its favorite only after durable publication.
    /// # Errors
    /// Preserves shared source, GIF validation, count/capacity, storage and account failures.
    pub async fn acquire_owned_gif(
        &self,
        source: FfiOwnedGifSource,
        title: String,
    ) -> Result<FfiOwnedGif, FfiOwnedGifError> {
        let gif = self
            .inner
            .expressions()
            .acquire_owned_gif(source.try_into()?, title)
            .await?;
        Ok((&gif).into())
    }

    /// The owned GIF this account keeps as a favorite that was saved from `source`, if any: a
    /// message's GIF shows it as already saved.
    /// # Errors
    /// Preserves invalid identity, closed account and durable read failures.
    pub async fn saved_owned_gif(
        &self,
        source: FfiOwnedGifSource,
    ) -> Result<Option<FfiOwnedGif>, FfiOwnedGifError> {
        Ok(self
            .inner
            .expressions()
            .saved_owned_gif(source.try_into()?)
            .await?
            .as_ref()
            .map(Into::into))
    }

    /// Adds/removes this exact account's owned favorite ref; other existing owners remain intact.
    /// # Errors
    /// Preserves invalid identity, absent source, favorite-count, durable and account failures.
    pub async fn favorite_owned_gif(
        &self,
        id: String,
        favorite: bool,
    ) -> Result<(), FfiOwnedGifError> {
        self.inner
            .expressions()
            .favorite_owned_gif(
                parse_uuid(&id).map_err(|_| FfiOwnedGifError::InvalidInput)?,
                favorite,
            )
            .await
            .map_err(Into::into)
    }

    /// Captures an ordinary SDK attachment for the composer; this does not save a draft or send.
    /// The returned snapshot retains original private expression provenance through draft/queue admission.
    /// # Errors
    /// Preserves invalid identity, unavailable/revoked source and ordinary staging failures.
    pub async fn select_owned_gif(
        &self,
        id: String,
    ) -> Result<FfiOutgoingAttachment, FfiOwnedGifError> {
        let attachment = self
            .inner
            .expressions()
            .select_owned_gif(parse_uuid(&id).map_err(|_| FfiOwnedGifError::InvalidInput)?)
            .await?;
        Ok((&attachment).into())
    }
}
