//! Account-authorized media selectors. Local cache digests are never retrieval capabilities.
use crate::{error::FfiError, identity::parse_uuid};
use papo_sdk_ui::sdk;

/// A whole encoded representation eligible for byte ranges.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRangeSource {
    /// An original backend blob authorized by the exact session.
    Blob {
        /// Opaque backend identifier; a local digest does not grant access.
        media_id: String,
    },
    /// An original attachment authorized through its message channel.
    Attachment {
        /// Backend attachment or embed UUID.
        id: String,
    },
    /// A backend-relayed video representation.
    EmbedVideo {
        /// Backend attachment or embed UUID.
        id: String,
    },
}
impl TryFrom<FfiRangeSource> for sdk::MediaSource {
    type Error = FfiError;
    fn try_from(value: FfiRangeSource) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiRangeSource::Blob { media_id } => Self::Blob(media_id),
            FfiRangeSource::Attachment { id } => Self::Attachment(parse_uuid(&id)?),
            FfiRangeSource::EmbedVideo { id } => Self::EmbedVideo(parse_uuid(&id)?),
        })
    }
}

/// An SDK media representation, resolved only through an owning session.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMediaSource {
    /// An original backend blob; authority is resolved by the owning session.
    Blob {
        /// Opaque backend identifier, distinct from a local cache digest.
        media_id: String,
    },
    /// The current server icon retained from server metadata; it has no independent download
    /// request.
    ServerIcon,
    /// An account-owned GIF retained by shared durable expression references; never fetched remotely.
    OwnedGif {
        /// SDK expression UUID, distinct from a backend attachment ID or content digest.
        id: String,
    },
    /// An original attachment authorized through its message channel.
    Attachment {
        /// Immutable backend attachment, embed or emoji UUID.
        id: String,
    },
    /// A backend-generated attachment thumbnail.
    Thumbnail {
        /// Immutable backend attachment, embed or emoji UUID.
        id: String,
    },
    /// A backend-relayed embed video.
    EmbedVideo {
        /// Immutable backend attachment, embed or emoji UUID.
        id: String,
    },
    /// The backend-relayed link-card image or video poster at one exact revision.
    EmbedImage {
        /// Backend embed UUID.
        embed: String,
        /// Exact backend revision text identifying this representation.
        revision: String,
    },
    /// An inclusive encoded byte range; this never grants access to a larger representation.
    Range {
        /// Whole representation eligible for a bounded range request.
        source: FfiRangeSource,
        /// First requested encoded byte, inclusive.
        start_bytes: u64,
        /// Last requested encoded byte, inclusive.
        end_bytes: u64,
    },
    /// A user avatar kept fresh by shared SDK cache and refresh policy.
    UserAvatar {
        /// Backend user UUID.
        user: String,
    },
    /// A webhook avatar kept fresh by shared SDK cache and refresh policy.
    WebhookAvatar {
        /// Backend webhook UUID.
        webhook: String,
    },
    /// Anonymous HTTPS media fetched without the Papo cookie jar.
    External {
        /// HTTPS provider URL; SDK validation and anonymous transport rules still apply.
        url: String,
    },
    /// An inline emoji representation from authenticated backend data.
    Emoji {
        /// Immutable backend attachment, embed or emoji UUID.
        id: String,
        /// Exact backend revision text identifying this representation.
        revision: String,
    },
    /// A future or nested representation that this binding cannot safely express.
    Unsupported,
}
impl TryFrom<FfiMediaSource> for sdk::MediaSource {
    type Error = FfiError;
    fn try_from(value: FfiMediaSource) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiMediaSource::Blob { media_id } => Self::Blob(media_id),
            FfiMediaSource::ServerIcon => Self::ServerIcon,
            FfiMediaSource::OwnedGif { id } => Self::OwnedGif(parse_uuid(&id)?),
            FfiMediaSource::Attachment { id } => Self::Attachment(parse_uuid(&id)?),
            FfiMediaSource::Thumbnail { id } => Self::Thumbnail(parse_uuid(&id)?),
            FfiMediaSource::EmbedVideo { id } => Self::EmbedVideo(parse_uuid(&id)?),
            FfiMediaSource::EmbedImage { embed, revision } => Self::EmbedImage {
                embed: parse_uuid(&embed)?,
                revision,
            },
            FfiMediaSource::Range {
                source,
                start_bytes,
                end_bytes,
            } => {
                if start_bytes > end_bytes {
                    return Err(FfiError::InvalidInput);
                }
                Self::Range {
                    source: Box::new(source.try_into()?),
                    start_bytes,
                    end_bytes,
                }
            }
            FfiMediaSource::UserAvatar { user } => Self::UserAvatar {
                user: parse_uuid(&user)?,
            },
            FfiMediaSource::WebhookAvatar { webhook } => Self::WebhookAvatar {
                webhook: parse_uuid(&webhook)?,
            },
            FfiMediaSource::External { url } => Self::External(url),
            FfiMediaSource::Emoji { id, revision } => Self::Emoji {
                id: parse_uuid(&id)?,
                revision,
            },
            FfiMediaSource::Unsupported => return Err(FfiError::Unsupported),
        })
    }
}
impl From<sdk::MediaSource> for FfiMediaSource {
    fn from(value: sdk::MediaSource) -> Self {
        match value {
            sdk::MediaSource::Blob(media_id) => Self::Blob { media_id },
            sdk::MediaSource::ServerIcon => Self::ServerIcon,
            sdk::MediaSource::OwnedGif(id) => Self::OwnedGif { id: id.to_string() },
            sdk::MediaSource::Attachment(id) => Self::Attachment { id: id.to_string() },
            sdk::MediaSource::Thumbnail(id) => Self::Thumbnail { id: id.to_string() },
            sdk::MediaSource::EmbedVideo(id) => Self::EmbedVideo { id: id.to_string() },
            sdk::MediaSource::EmbedImage { embed, revision } => Self::EmbedImage {
                embed: embed.to_string(),
                revision,
            },
            sdk::MediaSource::Range {
                source,
                start_bytes,
                end_bytes,
            } => {
                let source = match *source {
                    sdk::MediaSource::Blob(media_id) => FfiRangeSource::Blob { media_id },
                    sdk::MediaSource::Attachment(id) => {
                        FfiRangeSource::Attachment { id: id.to_string() }
                    }
                    sdk::MediaSource::EmbedVideo(id) => {
                        FfiRangeSource::EmbedVideo { id: id.to_string() }
                    }
                    _ => return Self::Unsupported,
                };
                Self::Range {
                    source,
                    start_bytes,
                    end_bytes,
                }
            }
            sdk::MediaSource::UserAvatar { user } => Self::UserAvatar {
                user: user.to_string(),
            },
            sdk::MediaSource::WebhookAvatar { webhook } => Self::WebhookAvatar {
                webhook: webhook.to_string(),
            },
            sdk::MediaSource::External(url) => Self::External { url },
            sdk::MediaSource::Emoji { id, revision } => Self::Emoji {
                id: id.to_string(),
                revision,
            },
            _ => Self::Unsupported,
        }
    }
}
impl From<&sdk::MediaSource> for FfiMediaSource {
    fn from(value: &sdk::MediaSource) -> Self {
        value.clone().into()
    }
}
