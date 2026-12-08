//! Typed operation fields; optional backend evidence and timestamp spellings remain intact.

use papo_sdk_ui::sdk::operations::records as wire;

/// Typed `CreateEmojiRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiCreateEmojiRequest {
    /// Backend `name` field.
    pub r#name: String,
    /// Backend `image_blob` field.
    pub r#image_blob: String,
    /// Backend `format` field.
    pub r#format: String,
}

impl From<wire::CreateEmojiRequest> for FfiCreateEmojiRequest {
    fn from(value: wire::CreateEmojiRequest) -> Self {
        Self {
            r#name: value.r#name,
            r#image_blob: value.r#image_blob,
            r#format: value.r#format,
        }
    }
}

impl From<FfiCreateEmojiRequest> for wire::CreateEmojiRequest {
    fn from(value: FfiCreateEmojiRequest) -> Self {
        Self {
            r#name: value.r#name,
            r#image_blob: value.r#image_blob,
            r#format: value.r#format,
        }
    }
}

/// Typed `Emoji` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiEmojiDefinition {
    /// Backend `id` field.
    pub r#id: Option<String>,
    /// Backend `name` field.
    pub r#name: Option<String>,
    /// Backend `format` field.
    pub r#format: Option<String>,
    /// Backend `image_blob` field.
    pub r#image_blob: Option<String>,
    /// Backend `created_by` field.
    pub r#created_by: Option<String>,
    /// Backend `created_at` field. Timestamp strings are preserved verbatim.
    pub r#created_at: Option<String>,
}

impl From<wire::Emoji> for FfiEmojiDefinition {
    fn from(value: wire::Emoji) -> Self {
        Self {
            r#id: value.r#id,
            r#name: value.r#name,
            r#format: value.r#format,
            r#image_blob: value.r#image_blob,
            r#created_by: value.r#created_by,
            r#created_at: value.r#created_at,
        }
    }
}

impl From<FfiEmojiDefinition> for wire::Emoji {
    fn from(value: FfiEmojiDefinition) -> Self {
        Self {
            r#id: value.r#id,
            r#name: value.r#name,
            r#format: value.r#format,
            r#image_blob: value.r#image_blob,
            r#created_by: value.r#created_by,
            r#created_at: value.r#created_at,
        }
    }
}
