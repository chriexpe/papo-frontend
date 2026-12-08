//! Typed operation fields; optional backend evidence and timestamp spellings remain intact.

use papo_sdk_ui::sdk::operations::records as wire;

/// Typed `DirectConversation` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiDirectConversation {
    /// Backend `id` field.
    pub r#id: String,
    /// Backend `user` field.
    pub r#user: crate::operation_wire::FfiUserSummary,
    /// Backend `created_at` field. Timestamp strings are preserved verbatim.
    pub r#created_at: String,
    /// Backend `last_message` field.
    pub r#last_message: Option<crate::operation_wire::FfiChannelLastMessage>,
    /// Backend `last_read_message` field.
    pub r#last_read_message: Option<String>,
    /// Backend `last_read_at` field. Timestamp strings are preserved verbatim.
    pub r#last_read_at: Option<String>,
    /// Backend `unread_count` field.
    pub r#unread_count: i64,
}

impl From<wire::DirectConversation> for FfiDirectConversation {
    fn from(value: wire::DirectConversation) -> Self {
        Self {
            r#id: value.r#id,
            r#user: value.r#user.into(),
            r#created_at: value.r#created_at,
            r#last_message: value.r#last_message.map(|value| value.into()),
            r#last_read_message: value.r#last_read_message,
            r#last_read_at: value.r#last_read_at,
            r#unread_count: value.r#unread_count,
        }
    }
}

impl From<FfiDirectConversation> for wire::DirectConversation {
    fn from(value: FfiDirectConversation) -> Self {
        Self {
            r#id: value.r#id,
            r#user: value.r#user.into(),
            r#created_at: value.r#created_at,
            r#last_message: value.r#last_message.map(|value| value.into()),
            r#last_read_message: value.r#last_read_message,
            r#last_read_at: value.r#last_read_at,
            r#unread_count: value.r#unread_count,
        }
    }
}

/// Typed `DirectConversationList` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiDirectConversationList {
    /// Backend `dms` field.
    pub r#dms: Vec<crate::operation_wire::FfiDirectConversation>,
}

impl From<wire::DirectConversationList> for FfiDirectConversationList {
    fn from(value: wire::DirectConversationList) -> Self {
        Self {
            r#dms: value.r#dms.into_iter().map(|value| value.into()).collect(),
        }
    }
}

impl From<FfiDirectConversationList> for wire::DirectConversationList {
    fn from(value: FfiDirectConversationList) -> Self {
        Self {
            r#dms: value.r#dms.into_iter().map(|value| value.into()).collect(),
        }
    }
}

/// Typed `UserSummary` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUserSummary {
    /// Backend `id` field.
    pub r#id: Option<String>,
    /// Backend `username` field.
    pub r#username: Option<String>,
    /// Backend `nickname` field.
    pub r#nickname: crate::operation_wire::FfiNullableText,
    /// Backend `banned` field.
    pub r#banned: Option<bool>,
    /// Backend `status` field.
    pub r#status: Option<String>,
    /// Backend `status_message` field.
    pub r#status_message: crate::operation_wire::FfiNullableText,
    /// Backend `typing` field.
    pub r#typing: crate::operation_wire::FfiNullableText,
    /// Backend `status_updated_at` field. Timestamp strings are preserved verbatim.
    pub r#status_updated_at: Option<String>,
    /// Backend `created_at` field. Timestamp strings are preserved verbatim.
    pub r#created_at: Option<String>,
    /// Backend `roles` field.
    pub r#roles: Option<Vec<crate::operation_wire::FfiBackendRoleSummary>>,
}

impl From<wire::UserSummary> for FfiUserSummary {
    fn from(value: wire::UserSummary) -> Self {
        Self {
            r#id: value.r#id,
            r#username: value.r#username,
            r#nickname: value.r#nickname.into(),
            r#banned: value.r#banned,
            r#status: value.r#status,
            r#status_message: value.r#status_message.into(),
            r#typing: value.r#typing.into(),
            r#status_updated_at: value.r#status_updated_at,
            r#created_at: value.r#created_at,
            r#roles: value
                .r#roles
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

impl From<FfiUserSummary> for wire::UserSummary {
    fn from(value: FfiUserSummary) -> Self {
        Self {
            r#id: value.r#id,
            r#username: value.r#username,
            r#nickname: value.r#nickname.into(),
            r#banned: value.r#banned,
            r#status: value.r#status,
            r#status_message: value.r#status_message.into(),
            r#typing: value.r#typing.into(),
            r#status_updated_at: value.r#status_updated_at,
            r#created_at: value.r#created_at,
            r#roles: value
                .r#roles
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

/// Typed `BlockListResponse` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiBlockListResponse {
    /// Backend `users` field.
    pub r#users: Vec<crate::operation_wire::FfiUserSummary>,
}

impl From<wire::BlockListResponse> for FfiBlockListResponse {
    fn from(value: wire::BlockListResponse) -> Self {
        Self {
            r#users: value
                .r#users
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<FfiBlockListResponse> for wire::BlockListResponse {
    fn from(value: FfiBlockListResponse) -> Self {
        Self {
            r#users: value
                .r#users
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}
