//! Typed operation fields; optional backend evidence and timestamp spellings remain intact.

use papo_sdk_ui::sdk::operations::records as wire;

/// Typed `MessageReactionGroup` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiMessageReactionGroup {
    /// Backend `emoji_id` field.
    pub r#emoji_id: Option<String>,
    /// Backend `unicode` field.
    pub r#unicode: Option<String>,
    /// Backend `count` field.
    pub r#count: Option<i64>,
    /// Backend `users` field.
    pub r#users: Option<Vec<crate::operation_wire::FfiMessageReactionUser>>,
}

impl From<wire::MessageReactionGroup> for FfiMessageReactionGroup {
    fn from(value: wire::MessageReactionGroup) -> Self {
        Self {
            r#emoji_id: value.r#emoji_id,
            r#unicode: value.r#unicode,
            r#count: value.r#count,
            r#users: value
                .r#users
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

impl From<FfiMessageReactionGroup> for wire::MessageReactionGroup {
    fn from(value: FfiMessageReactionGroup) -> Self {
        Self {
            r#emoji_id: value.r#emoji_id,
            r#unicode: value.r#unicode,
            r#count: value.r#count,
            r#users: value
                .r#users
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

/// Typed `MessageReactionUser` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiMessageReactionUser {
    /// Backend `id` field.
    pub r#id: Option<String>,
    /// Backend `user_id` field.
    pub r#user_id: Option<String>,
    /// Backend `created_at` field. Timestamp strings are preserved verbatim.
    pub r#created_at: Option<String>,
}

impl From<wire::MessageReactionUser> for FfiMessageReactionUser {
    fn from(value: wire::MessageReactionUser) -> Self {
        Self {
            r#id: value.r#id,
            r#user_id: value.r#user_id,
            r#created_at: value.r#created_at,
        }
    }
}

impl From<FfiMessageReactionUser> for wire::MessageReactionUser {
    fn from(value: FfiMessageReactionUser) -> Self {
        Self {
            r#id: value.r#id,
            r#user_id: value.r#user_id,
            r#created_at: value.r#created_at,
        }
    }
}

/// Typed `PinnedMessage` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiPinnedMessage {
    /// Backend `channel_id` field.
    pub r#channel_id: Option<String>,
    /// Backend `message_id` field.
    pub r#message_id: Option<String>,
    /// Backend `pinned_by` field.
    pub r#pinned_by: Option<String>,
    /// Backend `pinned_at` field. Timestamp strings are preserved verbatim.
    pub r#pinned_at: Option<String>,
}

impl From<wire::PinnedMessage> for FfiPinnedMessage {
    fn from(value: wire::PinnedMessage) -> Self {
        Self {
            r#channel_id: value.r#channel_id,
            r#message_id: value.r#message_id,
            r#pinned_by: value.r#pinned_by,
            r#pinned_at: value.r#pinned_at,
        }
    }
}

impl From<FfiPinnedMessage> for wire::PinnedMessage {
    fn from(value: FfiPinnedMessage) -> Self {
        Self {
            r#channel_id: value.r#channel_id,
            r#message_id: value.r#message_id,
            r#pinned_by: value.r#pinned_by,
            r#pinned_at: value.r#pinned_at,
        }
    }
}
