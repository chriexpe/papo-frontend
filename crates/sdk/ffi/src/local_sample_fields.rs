//! Raw local sample metadata translation; classification and card admission use the existing SDK UI.

use papo_sdk_ui::sdk;

use crate::embed_fields::{FfiEmbed, FfiEmbedMedia};

/// Local attachment metadata; no field is a media retrieval grant.
#[derive(Clone, uniffi::Record)]
pub struct FfiLocalSampleAttachment {
    /// Local asset UUID.
    pub id: String,
    /// Original fixture MIME type.
    pub mime_type: String,
    /// Native sample filename.
    pub original_file_name: String,
    /// Known fixture size in bytes, when supplied by the script.
    pub size_bytes: Option<i64>,
    /// Original width in pixels.
    pub width: Option<i64>,
    /// Original height in pixels.
    pub height: Option<i64>,
    /// Optional local poster UUID.
    pub thumbnail_id: Option<String>,
    /// Poster width in pixels.
    pub thumbnail_width: Option<i64>,
    /// Poster height in pixels.
    pub thumbnail_height: Option<i64>,
    /// Explicit fictional moderation state from the sample script.
    pub moderation_status: Option<String>,
}

impl From<FfiLocalSampleAttachment> for sdk::Attachment {
    fn from(value: FfiLocalSampleAttachment) -> Self {
        Self {
            id: Some(value.id),
            mime_type: Some(value.mime_type),
            original_file_name: Some(value.original_file_name),
            size_bytes: value.size_bytes,
            width: value.width,
            height: value.height,
            thumbnail_id: value.thumbnail_id,
            thumbnail_width: value.thumbnail_width,
            thumbnail_height: value.thumbnail_height,
            moderation_status: value.moderation_status,
            ..Self::default()
        }
    }
}

pub(crate) fn sample_embed(value: FfiEmbed) -> sdk::Embed {
    sdk::Embed {
        id: value.id,
        source_type: value.source_type,
        fetch_method: value.fetch_method,
        provider: value.provider,
        site_name: value.site_name,
        url: value.url,
        title: value.title,
        description: value.description,
        color: value.color,
        author: value.author.map(|author| sdk::EmbedAuthor {
            name: author.name,
            url: author.url,
            media: author.media.map(sample_embed_media),
        }),
        thumbnail: value.thumbnail.map(sample_embed_media),
        image: value.image.map(sample_embed_media),
        video: value.video.map(sample_embed_media),
        footer: value.footer.map(|footer| sdk::EmbedFooter {
            text: footer.text,
            icon: footer.icon.map(sample_embed_media),
        }),
        fields: value.fields.map(|fields| {
            fields
                .into_iter()
                .map(|field| sdk::EmbedField {
                    position: field.position,
                    name: field.name,
                    value: field.value,
                    inline: field.inline,
                })
                .collect()
        }),
        embed_url: value.embed_url,
        created_at: value.created_at,
        fetched_at: value.fetched_at,
    }
}

fn sample_embed_media(value: FfiEmbedMedia) -> sdk::EmbedMedia {
    sdk::EmbedMedia {
        url: value.url,
        mime_type: value.mime_type,
        width: value.width,
        height: value.height,
        size_bytes: value.size_bytes,
    }
}
