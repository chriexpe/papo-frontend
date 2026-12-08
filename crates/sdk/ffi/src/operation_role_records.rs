//! Typed operation fields; optional backend evidence and timestamp spellings remain intact.

use papo_sdk_ui::sdk::operations::records as wire;

/// Typed `Role` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiRoleDefinition {
    /// Backend `id` field.
    pub r#id: Option<String>,
    /// Backend `name` field.
    pub r#name: Option<String>,
    /// Backend `color` field.
    pub r#color: Option<String>,
    /// Backend `permissions` field.
    pub r#permissions: Option<crate::operation_wire::FfiRolePermissions>,
    /// Backend `created_at` field. Timestamp strings are preserved verbatim.
    pub r#created_at: Option<String>,
}

impl From<wire::Role> for FfiRoleDefinition {
    fn from(value: wire::Role) -> Self {
        Self {
            r#id: value.r#id,
            r#name: value.r#name,
            r#color: value.r#color,
            r#permissions: value.r#permissions.map(|value| value.into()),
            r#created_at: value.r#created_at,
        }
    }
}

impl From<FfiRoleDefinition> for wire::Role {
    fn from(value: FfiRoleDefinition) -> Self {
        Self {
            r#id: value.r#id,
            r#name: value.r#name,
            r#color: value.r#color,
            r#permissions: value.r#permissions.map(|value| value.into()),
            r#created_at: value.r#created_at,
        }
    }
}

/// Typed `RolePermissions` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiRolePermissions {
    /// Backend `manage_server` field.
    pub r#manage_server: Option<bool>,
    /// Backend `manage_channels` field.
    pub r#manage_channels: Option<bool>,
    /// Backend `manage_roles` field.
    pub r#manage_roles: Option<bool>,
    /// Backend `manage_webhooks` field.
    pub r#manage_webhooks: Option<bool>,
    /// Backend `ban_members` field.
    pub r#ban_members: Option<bool>,
    /// Backend `pin_message` field.
    pub r#pin_message: Option<bool>,
    /// Backend `everyone_message` field.
    pub r#everyone_message: Option<bool>,
    /// Backend `send_attachment` field.
    pub r#send_attachment: Option<bool>,
}

impl From<wire::RolePermissions> for FfiRolePermissions {
    fn from(value: wire::RolePermissions) -> Self {
        Self {
            r#manage_server: value.r#manage_server,
            r#manage_channels: value.r#manage_channels,
            r#manage_roles: value.r#manage_roles,
            r#manage_webhooks: value.r#manage_webhooks,
            r#ban_members: value.r#ban_members,
            r#pin_message: value.r#pin_message,
            r#everyone_message: value.r#everyone_message,
            r#send_attachment: value.r#send_attachment,
        }
    }
}

impl From<FfiRolePermissions> for wire::RolePermissions {
    fn from(value: FfiRolePermissions) -> Self {
        Self {
            r#manage_server: value.r#manage_server,
            r#manage_channels: value.r#manage_channels,
            r#manage_roles: value.r#manage_roles,
            r#manage_webhooks: value.r#manage_webhooks,
            r#ban_members: value.r#ban_members,
            r#pin_message: value.r#pin_message,
            r#everyone_message: value.r#everyone_message,
            r#send_attachment: value.r#send_attachment,
        }
    }
}

/// Typed `RoleListResponse` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiRoleListResponse {
    /// Backend `roles` field.
    pub r#roles: Option<Vec<crate::operation_wire::FfiRoleDefinition>>,
}

impl From<wire::RoleListResponse> for FfiRoleListResponse {
    fn from(value: wire::RoleListResponse) -> Self {
        Self {
            r#roles: value
                .r#roles
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

impl From<FfiRoleListResponse> for wire::RoleListResponse {
    fn from(value: FfiRoleListResponse) -> Self {
        Self {
            r#roles: value
                .r#roles
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

/// Typed `CreateRoleRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiCreateRoleRequest {
    /// Backend `name` field.
    pub r#name: String,
    /// Backend `color` field.
    pub r#color: Option<String>,
    /// Backend `permissions` field.
    pub r#permissions: Option<crate::operation_wire::FfiRolePermissions>,
    /// Backend `users` field.
    pub r#users: Option<Vec<String>>,
}

impl From<wire::CreateRoleRequest> for FfiCreateRoleRequest {
    fn from(value: wire::CreateRoleRequest) -> Self {
        Self {
            r#name: value.r#name,
            r#color: value.r#color,
            r#permissions: value.r#permissions.map(|value| value.into()),
            r#users: value.r#users,
        }
    }
}

impl From<FfiCreateRoleRequest> for wire::CreateRoleRequest {
    fn from(value: FfiCreateRoleRequest) -> Self {
        Self {
            r#name: value.r#name,
            r#color: value.r#color,
            r#permissions: value.r#permissions.map(|value| value.into()),
            r#users: value.r#users,
        }
    }
}

/// Typed `UserRole` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUserRole {
    /// Backend `user_id` field.
    pub r#user_id: Option<String>,
    /// Backend `role_id` field.
    pub r#role_id: Option<String>,
    /// Backend `assigned_at` field. Timestamp strings are preserved verbatim.
    pub r#assigned_at: Option<String>,
}

impl From<wire::UserRole> for FfiUserRole {
    fn from(value: wire::UserRole) -> Self {
        Self {
            r#user_id: value.r#user_id,
            r#role_id: value.r#role_id,
            r#assigned_at: value.r#assigned_at,
        }
    }
}

impl From<FfiUserRole> for wire::UserRole {
    fn from(value: FfiUserRole) -> Self {
        Self {
            r#user_id: value.r#user_id,
            r#role_id: value.r#role_id,
            r#assigned_at: value.r#assigned_at,
        }
    }
}

/// Typed `RoleSummary` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiBackendRoleSummary {
    /// Backend `id` field.
    pub r#id: Option<String>,
    /// Backend `name` field.
    pub r#name: Option<String>,
    /// Backend `color` field.
    pub r#color: Option<String>,
}

impl From<wire::RoleSummary> for FfiBackendRoleSummary {
    fn from(value: wire::RoleSummary) -> Self {
        Self {
            r#id: value.r#id,
            r#name: value.r#name,
            r#color: value.r#color,
        }
    }
}

impl From<FfiBackendRoleSummary> for wire::RoleSummary {
    fn from(value: FfiBackendRoleSummary) -> Self {
        Self {
            r#id: value.r#id,
            r#name: value.r#name,
            r#color: value.r#color,
        }
    }
}
