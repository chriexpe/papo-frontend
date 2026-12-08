//! Typed operation fields; optional backend evidence and timestamp spellings remain intact.

use papo_sdk_ui::sdk::operations::records as wire;

/// Typed `UpdateUserRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUpdateUserRequest {
    /// Backend `nickname` field.
    pub r#nickname: String,
    /// Backend `status` field.
    pub r#status: String,
    /// Backend `description` field.
    pub r#description: String,
    /// Backend `typing` field.
    pub r#typing: Option<String>,
}

impl From<wire::UpdateUserRequest> for FfiUpdateUserRequest {
    fn from(value: wire::UpdateUserRequest) -> Self {
        Self {
            r#nickname: value.r#nickname,
            r#status: value.r#status,
            r#description: value.r#description,
            r#typing: value.r#typing,
        }
    }
}

impl From<FfiUpdateUserRequest> for wire::UpdateUserRequest {
    fn from(value: FfiUpdateUserRequest) -> Self {
        Self {
            r#nickname: value.r#nickname,
            r#status: value.r#status,
            r#description: value.r#description,
            r#typing: value.r#typing,
        }
    }
}

/// Typed `UpdateStatusRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUpdateStatusRequest {
    /// Backend `status` field.
    pub r#status: Option<String>,
}

impl From<wire::UpdateStatusRequest> for FfiUpdateStatusRequest {
    fn from(value: wire::UpdateStatusRequest) -> Self {
        Self {
            r#status: value.r#status,
        }
    }
}

impl From<FfiUpdateStatusRequest> for wire::UpdateStatusRequest {
    fn from(value: FfiUpdateStatusRequest) -> Self {
        Self {
            r#status: value.r#status,
        }
    }
}

/// Typed `UpdateAvatarRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUpdateAvatarRequest {
    /// Backend `avatar` field.
    pub r#avatar: String,
    /// Backend `avatar_format` field.
    pub r#avatar_format: String,
}

impl From<wire::UpdateAvatarRequest> for FfiUpdateAvatarRequest {
    fn from(value: wire::UpdateAvatarRequest) -> Self {
        Self {
            r#avatar: value.r#avatar,
            r#avatar_format: value.r#avatar_format,
        }
    }
}

impl From<FfiUpdateAvatarRequest> for wire::UpdateAvatarRequest {
    fn from(value: FfiUpdateAvatarRequest) -> Self {
        Self {
            r#avatar: value.r#avatar,
            r#avatar_format: value.r#avatar_format,
        }
    }
}

/// Typed `UpdateBannerRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUpdateBannerRequest {
    /// Backend `banner` field.
    pub r#banner: String,
    /// Backend `banner_format` field.
    pub r#banner_format: String,
}

impl From<wire::UpdateBannerRequest> for FfiUpdateBannerRequest {
    fn from(value: wire::UpdateBannerRequest) -> Self {
        Self {
            r#banner: value.r#banner,
            r#banner_format: value.r#banner_format,
        }
    }
}

impl From<FfiUpdateBannerRequest> for wire::UpdateBannerRequest {
    fn from(value: FfiUpdateBannerRequest) -> Self {
        Self {
            r#banner: value.r#banner,
            r#banner_format: value.r#banner_format,
        }
    }
}

/// Typed `GenericResponse` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiGenericResponse {
    /// Backend `response` field.
    pub r#response: Option<String>,
}

impl From<wire::GenericResponse> for FfiGenericResponse {
    fn from(value: wire::GenericResponse) -> Self {
        Self {
            r#response: value.r#response,
        }
    }
}

impl From<FfiGenericResponse> for wire::GenericResponse {
    fn from(value: FfiGenericResponse) -> Self {
        Self {
            r#response: value.r#response,
        }
    }
}
