//! Typed operation fields; optional backend evidence and timestamp spellings remain intact.

use papo_sdk_ui::sdk::operations::records as wire;

/// Typed `Channel` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelDetails {
    /// Backend `id` field.
    pub r#id: Option<String>,
    /// Backend `name` field.
    pub r#name: Option<String>,
    /// Backend `type` field.
    pub r#type: Option<String>,
    /// Backend `position` field.
    pub r#position: Option<i64>,
    /// Backend `topic` field.
    pub r#topic: Option<String>,
    /// Backend `parent_id` field.
    pub r#parent_id: Option<String>,
    /// Backend `permissions` field.
    pub r#permissions: Option<Vec<crate::operation_wire::FfiChannelPermissionEntry>>,
    /// Backend `created_at` field. Timestamp strings are preserved verbatim.
    pub r#created_at: Option<String>,
    /// Backend `last_message` field.
    pub r#last_message: Option<crate::operation_wire::FfiChannelLastMessage>,
    /// Backend `last_read_message` field.
    pub r#last_read_message: Option<String>,
    /// Backend `last_read_at` field. Timestamp strings are preserved verbatim.
    pub r#last_read_at: Option<String>,
    /// Backend `notification_settings` field.
    pub r#notification_settings: Option<String>,
}

impl From<wire::Channel> for FfiChannelDetails {
    fn from(value: wire::Channel) -> Self {
        Self {
            r#id: value.r#id,
            r#name: value.r#name,
            r#type: value.r#type,
            r#position: value.r#position,
            r#topic: value.r#topic,
            r#parent_id: value.r#parent_id,
            r#permissions: value
                .r#permissions
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
            r#created_at: value.r#created_at,
            r#last_message: value.r#last_message.map(|value| value.into()),
            r#last_read_message: value.r#last_read_message,
            r#last_read_at: value.r#last_read_at,
            r#notification_settings: value.r#notification_settings,
        }
    }
}

impl From<FfiChannelDetails> for wire::Channel {
    fn from(value: FfiChannelDetails) -> Self {
        Self {
            r#id: value.r#id,
            r#name: value.r#name,
            r#type: value.r#type,
            r#position: value.r#position,
            r#topic: value.r#topic,
            r#parent_id: value.r#parent_id,
            r#permissions: value
                .r#permissions
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
            r#created_at: value.r#created_at,
            r#last_message: value.r#last_message.map(|value| value.into()),
            r#last_read_message: value.r#last_read_message,
            r#last_read_at: value.r#last_read_at,
            r#notification_settings: value.r#notification_settings,
        }
    }
}

/// Typed `ChannelLastMessage` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelLastMessage {
    /// Backend `id` field.
    pub r#id: Option<String>,
    /// Backend `content` field.
    pub r#content: Option<String>,
    /// Backend `author_id` field.
    pub r#author_id: Option<String>,
    /// Backend `author_username` field.
    pub r#author_username: Option<String>,
    /// Backend `created_at` field. Timestamp strings are preserved verbatim.
    pub r#created_at: Option<String>,
}

impl From<wire::ChannelLastMessage> for FfiChannelLastMessage {
    fn from(value: wire::ChannelLastMessage) -> Self {
        Self {
            r#id: value.r#id,
            r#content: value.r#content,
            r#author_id: value.r#author_id,
            r#author_username: value.r#author_username,
            r#created_at: value.r#created_at,
        }
    }
}

impl From<FfiChannelLastMessage> for wire::ChannelLastMessage {
    fn from(value: FfiChannelLastMessage) -> Self {
        Self {
            r#id: value.r#id,
            r#content: value.r#content,
            r#author_id: value.r#author_id,
            r#author_username: value.r#author_username,
            r#created_at: value.r#created_at,
        }
    }
}

/// Typed `ChannelPermissions` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelPermissions {
    /// Backend `read_channel` field.
    pub r#read_channel: Option<bool>,
    /// Backend `send_messages` field.
    pub r#send_messages: Option<bool>,
    /// Backend `delete_messages` field.
    pub r#delete_messages: Option<bool>,
    /// Backend `connect_voice` field.
    pub r#connect_voice: Option<bool>,
}

impl From<wire::ChannelPermissions> for FfiChannelPermissions {
    fn from(value: wire::ChannelPermissions) -> Self {
        Self {
            r#read_channel: value.r#read_channel,
            r#send_messages: value.r#send_messages,
            r#delete_messages: value.r#delete_messages,
            r#connect_voice: value.r#connect_voice,
        }
    }
}

impl From<FfiChannelPermissions> for wire::ChannelPermissions {
    fn from(value: FfiChannelPermissions) -> Self {
        Self {
            r#read_channel: value.r#read_channel,
            r#send_messages: value.r#send_messages,
            r#delete_messages: value.r#delete_messages,
            r#connect_voice: value.r#connect_voice,
        }
    }
}

/// Typed `ChannelPermissionEntry` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelPermissionEntry {
    /// Backend `role_id` field.
    pub r#role_id: Option<String>,
    /// Backend `role_name` field.
    pub r#role_name: Option<String>,
    /// Backend `permissions` field.
    pub r#permissions: Option<crate::operation_wire::FfiChannelPermissions>,
}

impl From<wire::ChannelPermissionEntry> for FfiChannelPermissionEntry {
    fn from(value: wire::ChannelPermissionEntry) -> Self {
        Self {
            r#role_id: value.r#role_id,
            r#role_name: value.r#role_name,
            r#permissions: value.r#permissions.map(|value| value.into()),
        }
    }
}

impl From<FfiChannelPermissionEntry> for wire::ChannelPermissionEntry {
    fn from(value: FfiChannelPermissionEntry) -> Self {
        Self {
            r#role_id: value.r#role_id,
            r#role_name: value.r#role_name,
            r#permissions: value.r#permissions.map(|value| value.into()),
        }
    }
}

/// Typed `ChannelUserSetting` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelUserSetting {
    /// Backend `user_id` field.
    pub r#user_id: Option<String>,
    /// Backend `channel_id` field.
    pub r#channel_id: Option<String>,
    /// Backend `notification_settings` field.
    pub r#notification_settings: Option<String>,
    /// Backend `updated_at` field. Timestamp strings are preserved verbatim.
    pub r#updated_at: Option<String>,
}

impl From<wire::ChannelUserSetting> for FfiChannelUserSetting {
    fn from(value: wire::ChannelUserSetting) -> Self {
        Self {
            r#user_id: value.r#user_id,
            r#channel_id: value.r#channel_id,
            r#notification_settings: value.r#notification_settings,
            r#updated_at: value.r#updated_at,
        }
    }
}

impl From<FfiChannelUserSetting> for wire::ChannelUserSetting {
    fn from(value: FfiChannelUserSetting) -> Self {
        Self {
            r#user_id: value.r#user_id,
            r#channel_id: value.r#channel_id,
            r#notification_settings: value.r#notification_settings,
            r#updated_at: value.r#updated_at,
        }
    }
}
