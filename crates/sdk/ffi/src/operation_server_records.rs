//! Typed operation fields; optional backend evidence and timestamp spellings remain intact.

use papo_sdk_ui::sdk::operations::records as wire;

/// Typed `Server` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerDetails {
    /// Backend `id` field.
    pub r#id: Option<String>,
    /// Backend `name` field.
    pub r#name: Option<String>,
    /// Backend `icon_blob` field.
    pub r#icon_blob: Option<String>,
    /// Backend `icon_format` field.
    pub r#icon_format: Option<String>,
    /// Backend `owner_id` field.
    pub r#owner_id: Option<String>,
    /// Backend `public` field.
    pub r#public: Option<bool>,
    /// Backend `owner_username` field.
    pub r#owner_username: Option<String>,
    /// Backend `created_at` field. Timestamp strings are preserved verbatim.
    pub r#created_at: Option<String>,
    /// Backend `channel_count` field.
    pub r#channel_count: Option<i64>,
    /// Backend `member_count` field.
    pub r#member_count: Option<i64>,
    /// Backend `role_count` field.
    pub r#role_count: Option<i64>,
}

impl From<wire::Server> for FfiServerDetails {
    fn from(value: wire::Server) -> Self {
        Self {
            r#id: value.r#id,
            r#name: value.r#name,
            r#icon_blob: value.r#icon_blob,
            r#icon_format: value.r#icon_format,
            r#owner_id: value.r#owner_id,
            r#public: value.r#public,
            r#owner_username: value.r#owner_username,
            r#created_at: value.r#created_at,
            r#channel_count: value.r#channel_count,
            r#member_count: value.r#member_count,
            r#role_count: value.r#role_count,
        }
    }
}

impl From<FfiServerDetails> for wire::Server {
    fn from(value: FfiServerDetails) -> Self {
        Self {
            r#id: value.r#id,
            r#name: value.r#name,
            r#icon_blob: value.r#icon_blob,
            r#icon_format: value.r#icon_format,
            r#owner_id: value.r#owner_id,
            r#public: value.r#public,
            r#owner_username: value.r#owner_username,
            r#created_at: value.r#created_at,
            r#channel_count: value.r#channel_count,
            r#member_count: value.r#member_count,
            r#role_count: value.r#role_count,
        }
    }
}
