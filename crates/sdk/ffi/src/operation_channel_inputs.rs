//! Typed operation fields; optional backend evidence and timestamp spellings remain intact.

use papo_sdk_ui::sdk::operations::records as wire;

/// Typed `CreateChannelRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiCreateChannelRequest {
    /// Backend `name` field.
    pub r#name: String,
    /// Backend `type` field.
    pub r#type: Option<String>,
    /// Backend `topic` field.
    pub r#topic: Option<String>,
    /// Backend `parent_id` field.
    pub r#parent_id: Option<String>,
    /// Backend `access_roles` field.
    pub r#access_roles: Option<Vec<String>>,
}

impl From<wire::CreateChannelRequest> for FfiCreateChannelRequest {
    fn from(value: wire::CreateChannelRequest) -> Self {
        Self {
            r#name: value.r#name,
            r#type: value.r#type,
            r#topic: value.r#topic,
            r#parent_id: value.r#parent_id,
            r#access_roles: value.r#access_roles,
        }
    }
}

impl From<FfiCreateChannelRequest> for wire::CreateChannelRequest {
    fn from(value: FfiCreateChannelRequest) -> Self {
        Self {
            r#name: value.r#name,
            r#type: value.r#type,
            r#topic: value.r#topic,
            r#parent_id: value.r#parent_id,
            r#access_roles: value.r#access_roles,
        }
    }
}

/// Typed `UpdateChannelRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUpdateChannelRequest {
    /// Backend `name` field.
    pub r#name: String,
    /// Backend `topic` field.
    pub r#topic: Option<String>,
}

impl From<wire::UpdateChannelRequest> for FfiUpdateChannelRequest {
    fn from(value: wire::UpdateChannelRequest) -> Self {
        Self {
            r#name: value.r#name,
            r#topic: value.r#topic,
        }
    }
}

impl From<FfiUpdateChannelRequest> for wire::UpdateChannelRequest {
    fn from(value: FfiUpdateChannelRequest) -> Self {
        Self {
            r#name: value.r#name,
            r#topic: value.r#topic,
        }
    }
}

/// Typed `ChangeChannelPositionRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiChangeChannelPositionRequest {
    /// Backend `old_position` field.
    pub r#old_position: i64,
    /// Backend `new_position` field.
    pub r#new_position: i64,
    /// Backend `parent_id` field.
    pub r#parent_id: Option<String>,
}

impl From<wire::ChangeChannelPositionRequest> for FfiChangeChannelPositionRequest {
    fn from(value: wire::ChangeChannelPositionRequest) -> Self {
        Self {
            r#old_position: value.r#old_position,
            r#new_position: value.r#new_position,
            r#parent_id: value.r#parent_id,
        }
    }
}

impl From<FfiChangeChannelPositionRequest> for wire::ChangeChannelPositionRequest {
    fn from(value: FfiChangeChannelPositionRequest) -> Self {
        Self {
            r#old_position: value.r#old_position,
            r#new_position: value.r#new_position,
            r#parent_id: value.r#parent_id,
        }
    }
}

/// Typed `ChannelPermissionsResponse` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelPermissionsResponse {
    /// Backend `channel_id` field.
    pub r#channel_id: Option<String>,
    /// Backend `permissions` field.
    pub r#permissions: Option<Vec<crate::operation_wire::FfiChannelPermissionEntry>>,
}

impl From<wire::ChannelPermissionsResponse> for FfiChannelPermissionsResponse {
    fn from(value: wire::ChannelPermissionsResponse) -> Self {
        Self {
            r#channel_id: value.r#channel_id,
            r#permissions: value
                .r#permissions
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

impl From<FfiChannelPermissionsResponse> for wire::ChannelPermissionsResponse {
    fn from(value: FfiChannelPermissionsResponse) -> Self {
        Self {
            r#channel_id: value.r#channel_id,
            r#permissions: value
                .r#permissions
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

/// Typed `UpdateChannelPermissionsRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUpdateChannelPermissionsRequest {
    /// Backend `permissions` field.
    pub r#permissions: crate::operation_wire::FfiChannelPermissions,
}

impl From<wire::UpdateChannelPermissionsRequest> for FfiUpdateChannelPermissionsRequest {
    fn from(value: wire::UpdateChannelPermissionsRequest) -> Self {
        Self {
            r#permissions: value.r#permissions.into(),
        }
    }
}

impl From<FfiUpdateChannelPermissionsRequest> for wire::UpdateChannelPermissionsRequest {
    fn from(value: FfiUpdateChannelPermissionsRequest) -> Self {
        Self {
            r#permissions: value.r#permissions.into(),
        }
    }
}

/// Typed `UpdateChannelPermissionsResponse` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUpdateChannelPermissionsResponse {
    /// Backend `channel_id` field.
    pub r#channel_id: Option<String>,
    /// Backend `role_id` field.
    pub r#role_id: Option<String>,
    /// Backend `permissions` field.
    pub r#permissions: Option<crate::operation_wire::FfiChannelPermissions>,
}

impl From<wire::UpdateChannelPermissionsResponse> for FfiUpdateChannelPermissionsResponse {
    fn from(value: wire::UpdateChannelPermissionsResponse) -> Self {
        Self {
            r#channel_id: value.r#channel_id,
            r#role_id: value.r#role_id,
            r#permissions: value.r#permissions.map(|value| value.into()),
        }
    }
}

impl From<FfiUpdateChannelPermissionsResponse> for wire::UpdateChannelPermissionsResponse {
    fn from(value: FfiUpdateChannelPermissionsResponse) -> Self {
        Self {
            r#channel_id: value.r#channel_id,
            r#role_id: value.r#role_id,
            r#permissions: value.r#permissions.map(|value| value.into()),
        }
    }
}
