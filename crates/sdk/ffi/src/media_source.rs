//! Account-authorized media selectors. Local cache digests are never retrieval capabilities.
use crate::{error::FfiError, identity::parse_uuid};
use papo_sdk_ui::sdk;

/// A whole encoded representation eligible for byte ranges.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRangeSource {
    Blob { media_id: String },
    Attachment { id: String },
    EmbedVideo { id: String },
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
    Blob {
        media_id: String,
    },
    ServerIcon,
    Attachment {
        id: String,
    },
    Thumbnail {
        id: String,
    },
    EmbedVideo {
        id: String,
    },
    EmbedImage {
        embed: String,
        revision: String,
    },
    Range {
        source: FfiRangeSource,
        start_bytes: u64,
        end_bytes: u64,
    },
    UserAvatar {
        user: String,
    },
    WebhookAvatar {
        webhook: String,
    },
    External {
        url: String,
    },
    Emoji {
        id: String,
        revision: String,
    },
    Unsupported,
}
impl TryFrom<FfiMediaSource> for sdk::MediaSource {
    type Error = FfiError;
    fn try_from(value: FfiMediaSource) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiMediaSource::Blob { media_id } => Self::Blob(media_id),
            FfiMediaSource::ServerIcon => Self::ServerIcon,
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
