//! Immutable message metadata translation; SDK owns admission and media authorization.

use papo_sdk_ui::sdk as sdk;

/// Typed `Attachment` metadata. Absent fields remain absent; timestamps retain their exact spelling.
#[derive(Clone, uniffi::Record)]
pub struct FfiAttachment {
    /// SDK `id` metadata.
    pub id: Option<String>,
    /// SDK `mime_type` metadata.
    pub mime_type: Option<String>,
    /// SDK `original_file_name` metadata.
    pub original_file_name: Option<String>,
    /// SDK `size_bytes` metadata.
    pub size_bytes: Option<i64>,
    /// SDK `width` metadata.
    pub width: Option<i64>,
    /// SDK `height` metadata.
    pub height: Option<i64>,
    /// SDK `thumbnail_id` metadata.
    pub thumbnail_id: Option<String>,
    /// SDK `thumbnail_width` metadata.
    pub thumbnail_width: Option<i64>,
    /// SDK `thumbnail_height` metadata.
    pub thumbnail_height: Option<i64>,
    /// SDK `created_at` metadata.
    pub created_at: Option<String>,
    /// SDK `moderation_status` metadata.
    pub moderation_status: Option<String>,
    /// SDK `spoiler` metadata.
    pub spoiler: Option<bool>,
    /// Shared classification, including audio-only containers and the large-picture limit.
    pub kind: crate::presentation_media::FfiAttachmentKind,
    /// Shared size evidence; native code never guesses from an absent width.
    pub media_size: crate::presentation_media::FfiMediaSize,
    /// Shared interpretation of the server's moderation state.
    pub moderation: crate::presentation_media::FfiModeration,
    /// Shared spoiler/sensitive-content decision; actual reveal state is native.
    pub hidden_until_revealed: bool,
}

impl From<&sdk::Attachment> for FfiAttachment {
    fn from(value: &sdk::Attachment) -> Self {
        Self {
            id: value.id.clone(),
            mime_type: value.mime_type.clone(),
            original_file_name: value.original_file_name.clone(),
            size_bytes: value.size_bytes,
            width: value.width,
            height: value.height,
            thumbnail_id: value.thumbnail_id.clone(),
            thumbnail_width: value.thumbnail_width,
            thumbnail_height: value.thumbnail_height,
            created_at: value.created_at.clone(),
            moderation_status: value.moderation_status.clone(),
            spoiler: value.spoiler,
            kind: papo_sdk_ui::AttachmentKind::of(value).into(),
            media_size: papo_sdk_ui::MediaSize::of(value).into(),
            moderation: papo_sdk_ui::Moderation::of(value).into(),
            hidden_until_revealed: papo_sdk_ui::hidden_until_revealed(value),
        }
    }
}

/// Typed `ExternalAuthor` metadata. Absent fields remain absent; timestamps retain their exact spelling.
#[derive(Clone, uniffi::Record)]
pub struct FfiExternalAuthor {
    /// SDK `source` metadata.
    pub source: Option<String>,
    /// SDK `id` metadata.
    pub id: Option<String>,
    /// SDK `name` metadata.
    pub name: Option<String>,
    /// SDK `avatar_url` metadata.
    pub avatar_url: Option<String>,
    /// SDK `profile_url` metadata.
    pub profile_url: Option<String>,
}

impl From<&sdk::ExternalAuthor> for FfiExternalAuthor {
    fn from(value: &sdk::ExternalAuthor) -> Self {
        Self {
            source: value.source.clone(),
            id: value.id.clone(),
            name: value.name.clone(),
            avatar_url: value.avatar_url.clone(),
            profile_url: value.profile_url.clone(),
        }
    }
}
