//! Immutable message metadata translation; SDK owns admission and media authorization.

use papo_sdk_ui::sdk;

/// Typed `Embed` metadata. Absent fields remain absent; timestamps retain their exact spelling.
#[derive(Clone, uniffi::Record)]
pub struct FfiEmbed {
    /// SDK `id` metadata.
    pub id: Option<String>,
    /// SDK `source_type` metadata.
    pub source_type: Option<String>,
    /// SDK `fetch_method` metadata.
    pub fetch_method: Option<String>,
    /// SDK `provider` metadata.
    pub provider: Option<String>,
    /// SDK `site_name` metadata.
    pub site_name: Option<String>,
    /// SDK `url` metadata.
    pub url: Option<String>,
    /// SDK `title` metadata.
    pub title: Option<String>,
    /// SDK `description` metadata.
    pub description: Option<String>,
    /// SDK `color` metadata.
    pub color: Option<String>,
    /// SDK `author` metadata.
    pub author: Option<FfiEmbedAuthor>,
    /// SDK `thumbnail` metadata.
    pub thumbnail: Option<FfiEmbedMedia>,
    /// SDK `image` metadata.
    pub image: Option<FfiEmbedMedia>,
    /// SDK `video` metadata.
    pub video: Option<FfiEmbedMedia>,
    /// SDK `footer` metadata.
    pub footer: Option<FfiEmbedFooter>,
    /// SDK `fields` metadata.
    pub fields: Option<Vec<FfiEmbedField>>,
    /// SDK `embed_url` metadata.
    pub embed_url: Option<String>,
    /// SDK `created_at` metadata.
    pub created_at: Option<String>,
    /// SDK `fetched_at` metadata.
    pub fetched_at: Option<String>,
}

impl From<&sdk::Embed> for FfiEmbed {
    fn from(value: &sdk::Embed) -> Self {
        Self {
            id: value.id.clone(),
            source_type: value.source_type.clone(),
            fetch_method: value.fetch_method.clone(),
            provider: value.provider.clone(),
            site_name: value.site_name.clone(),
            url: value.url.clone(),
            title: value.title.clone(),
            description: value.description.clone(),
            color: value.color.clone(),
            author: value.author.as_ref().map(Into::into),
            thumbnail: value.thumbnail.as_ref().map(Into::into),
            image: value.image.as_ref().map(Into::into),
            video: value.video.as_ref().map(Into::into),
            footer: value.footer.as_ref().map(Into::into),
            fields: value
                .fields
                .as_ref()
                .map(|items| items.iter().map(Into::into).collect()),
            embed_url: value.embed_url.clone(),
            created_at: value.created_at.clone(),
            fetched_at: value.fetched_at.clone(),
        }
    }
}

/// Typed `EmbedAuthor` metadata. Absent fields remain absent; timestamps retain their exact spelling.
#[derive(Clone, uniffi::Record)]
pub struct FfiEmbedAuthor {
    /// SDK `name` metadata.
    pub name: Option<String>,
    /// SDK `url` metadata.
    pub url: Option<String>,
    /// SDK `media` metadata.
    pub media: Option<FfiEmbedMedia>,
}

impl From<&sdk::EmbedAuthor> for FfiEmbedAuthor {
    fn from(value: &sdk::EmbedAuthor) -> Self {
        Self {
            name: value.name.clone(),
            url: value.url.clone(),
            media: value.media.as_ref().map(Into::into),
        }
    }
}

/// Typed `EmbedMedia` metadata. Absent fields remain absent; timestamps retain their exact spelling.
#[derive(Clone, uniffi::Record)]
pub struct FfiEmbedMedia {
    /// SDK `url` metadata.
    pub url: Option<String>,
    /// SDK `mime_type` metadata.
    pub mime_type: Option<String>,
    /// SDK `width` metadata.
    pub width: Option<i64>,
    /// SDK `height` metadata.
    pub height: Option<i64>,
    /// SDK `size_bytes` metadata.
    pub size_bytes: Option<i64>,
}

impl From<&sdk::EmbedMedia> for FfiEmbedMedia {
    fn from(value: &sdk::EmbedMedia) -> Self {
        Self {
            url: value.url.clone(),
            mime_type: value.mime_type.clone(),
            width: value.width,
            height: value.height,
            size_bytes: value.size_bytes,
        }
    }
}

/// Typed `EmbedFooter` metadata. Absent fields remain absent; timestamps retain their exact spelling.
#[derive(Clone, uniffi::Record)]
pub struct FfiEmbedFooter {
    /// SDK `text` metadata.
    pub text: Option<String>,
    /// SDK `icon` metadata.
    pub icon: Option<FfiEmbedMedia>,
}

impl From<&sdk::EmbedFooter> for FfiEmbedFooter {
    fn from(value: &sdk::EmbedFooter) -> Self {
        Self {
            text: value.text.clone(),
            icon: value.icon.as_ref().map(Into::into),
        }
    }
}

/// Typed `EmbedField` metadata. Absent fields remain absent; timestamps retain their exact spelling.
#[derive(Clone, uniffi::Record)]
pub struct FfiEmbedField {
    /// SDK `position` metadata.
    pub position: Option<i64>,
    /// SDK `name` metadata.
    pub name: Option<String>,
    /// SDK `value` metadata.
    pub value: Option<String>,
    /// SDK `inline` metadata.
    pub inline: Option<bool>,
}

impl From<&sdk::EmbedField> for FfiEmbedField {
    fn from(value: &sdk::EmbedField) -> Self {
        Self {
            position: value.position,
            name: value.name.clone(),
            value: value.value.clone(),
            inline: value.inline,
        }
    }
}
