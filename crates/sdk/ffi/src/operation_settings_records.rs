//! Typed operation fields; optional backend evidence and timestamp spellings remain intact.

use papo_sdk_ui::sdk::operations::records as wire;

/// Typed `UserConfig` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUserConfig {
    /// Backend `theme` field.
    pub r#theme: Option<String>,
    /// Backend `notifications` field.
    pub r#notifications: Option<crate::operation_wire::FfiServerNotifications>,
    /// Backend `display` field.
    pub r#display: Option<crate::operation_wire::FfiDisplayPreferences>,
}

impl From<wire::UserConfig> for FfiUserConfig {
    fn from(value: wire::UserConfig) -> Self {
        Self {
            r#theme: value.r#theme,
            r#notifications: value.r#notifications.map(|value| value.into()),
            r#display: value.r#display.map(|value| value.into()),
        }
    }
}

impl From<FfiUserConfig> for wire::UserConfig {
    fn from(value: FfiUserConfig) -> Self {
        Self {
            r#theme: value.r#theme,
            r#notifications: value.r#notifications.map(|value| value.into()),
            r#display: value.r#display.map(|value| value.into()),
        }
    }
}

/// Typed `Display` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiDisplayPreferences {
    /// Backend `fontSize` field.
    pub r#font_size: Option<String>,
    /// Backend `messageDensity` field.
    pub r#message_density: Option<String>,
    /// Backend `showTimestamps` field.
    pub r#show_timestamps: Option<bool>,
    /// Backend `showAvatars` field.
    pub r#show_avatars: Option<bool>,
}

impl From<wire::Display> for FfiDisplayPreferences {
    fn from(value: wire::Display) -> Self {
        Self {
            r#font_size: value.r#font_size,
            r#message_density: value.r#message_density,
            r#show_timestamps: value.r#show_timestamps,
            r#show_avatars: value.r#show_avatars,
        }
    }
}

impl From<FfiDisplayPreferences> for wire::Display {
    fn from(value: FfiDisplayPreferences) -> Self {
        Self {
            r#font_size: value.r#font_size,
            r#message_density: value.r#message_density,
            r#show_timestamps: value.r#show_timestamps,
            r#show_avatars: value.r#show_avatars,
        }
    }
}

/// Typed `Notifications` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerNotifications {
    /// Backend `enabled` field.
    pub r#enabled: Option<bool>,
    /// Backend `messagePreview` field.
    pub r#message_preview: Option<bool>,
    /// Backend `sound` field.
    pub r#sound: Option<bool>,
    /// Backend `mentions` field.
    pub r#mentions: Option<bool>,
}

impl From<wire::Notifications> for FfiServerNotifications {
    fn from(value: wire::Notifications) -> Self {
        Self {
            r#enabled: value.r#enabled,
            r#message_preview: value.r#message_preview,
            r#sound: value.r#sound,
            r#mentions: value.r#mentions,
        }
    }
}

impl From<FfiServerNotifications> for wire::Notifications {
    fn from(value: FfiServerNotifications) -> Self {
        Self {
            r#enabled: value.r#enabled,
            r#message_preview: value.r#message_preview,
            r#sound: value.r#sound,
            r#mentions: value.r#mentions,
        }
    }
}

/// Typed `UserSettings` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUserSettings {
    /// Backend `user_id` field.
    pub r#user_id: Option<String>,
    /// Backend `version` field.
    pub r#version: Option<i64>,
    /// Backend `config` field.
    pub r#config: Option<crate::operation_wire::FfiUserConfig>,
    /// Backend `updated_at` field. Timestamp strings are preserved verbatim.
    pub r#updated_at: Option<String>,
}

impl From<wire::UserSettings> for FfiUserSettings {
    fn from(value: wire::UserSettings) -> Self {
        Self {
            r#user_id: value.r#user_id,
            r#version: value.r#version,
            r#config: value.r#config.map(|value| value.into()),
            r#updated_at: value.r#updated_at,
        }
    }
}

impl From<FfiUserSettings> for wire::UserSettings {
    fn from(value: FfiUserSettings) -> Self {
        Self {
            r#user_id: value.r#user_id,
            r#version: value.r#version,
            r#config: value.r#config.map(|value| value.into()),
            r#updated_at: value.r#updated_at,
        }
    }
}

/// Typed `UpdateUserSettingsRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUpdateUserSettingsRequest {
    /// Backend `config` field.
    pub r#config: crate::operation_wire::FfiUserConfig,
}

impl From<wire::UpdateUserSettingsRequest> for FfiUpdateUserSettingsRequest {
    fn from(value: wire::UpdateUserSettingsRequest) -> Self {
        Self {
            r#config: value.r#config.into(),
        }
    }
}

impl From<FfiUpdateUserSettingsRequest> for wire::UpdateUserSettingsRequest {
    fn from(value: FfiUpdateUserSettingsRequest) -> Self {
        Self {
            r#config: value.r#config.into(),
        }
    }
}

/// Typed `UpdateChannelUserSettingRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUpdateChannelUserSettingRequest {
    /// Backend `notification_settings` field.
    pub r#notification_settings: String,
}

impl From<wire::UpdateChannelUserSettingRequest> for FfiUpdateChannelUserSettingRequest {
    fn from(value: wire::UpdateChannelUserSettingRequest) -> Self {
        Self {
            r#notification_settings: value.r#notification_settings,
        }
    }
}

impl From<FfiUpdateChannelUserSettingRequest> for wire::UpdateChannelUserSettingRequest {
    fn from(value: FfiUpdateChannelUserSettingRequest) -> Self {
        Self {
            r#notification_settings: value.r#notification_settings,
        }
    }
}
