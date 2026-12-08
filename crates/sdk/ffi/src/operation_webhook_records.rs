//! Typed operation fields; optional backend evidence and timestamp spellings remain intact.

use papo_sdk_ui::sdk::operations::records as wire;

/// Typed `Webhook` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiWebhook {
    /// Backend `id` field.
    pub r#id: Option<String>,
    /// Backend `channel_id` field.
    pub r#channel_id: Option<String>,
    /// Backend `name` field.
    pub r#name: Option<String>,
    /// Backend `display_name` field.
    pub r#display_name: Option<String>,
    /// Backend `created_by` field.
    pub r#created_by: Option<String>,
    /// Backend `created_at` field. Timestamp strings are preserved verbatim.
    pub r#created_at: Option<String>,
    /// Backend `revoked_at` field. Timestamp strings are preserved verbatim.
    pub r#revoked_at: Option<String>,
}

impl From<wire::Webhook> for FfiWebhook {
    fn from(value: wire::Webhook) -> Self {
        Self {
            r#id: value.r#id,
            r#channel_id: value.r#channel_id,
            r#name: value.r#name,
            r#display_name: value.r#display_name,
            r#created_by: value.r#created_by,
            r#created_at: value.r#created_at,
            r#revoked_at: value.r#revoked_at,
        }
    }
}

impl From<FfiWebhook> for wire::Webhook {
    fn from(value: FfiWebhook) -> Self {
        Self {
            r#id: value.r#id,
            r#channel_id: value.r#channel_id,
            r#name: value.r#name,
            r#display_name: value.r#display_name,
            r#created_by: value.r#created_by,
            r#created_at: value.r#created_at,
            r#revoked_at: value.r#revoked_at,
        }
    }
}

/// Typed `WebhookListResponse` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiWebhookListResponse {
    /// Backend `webhooks` field.
    pub r#webhooks: Option<Vec<crate::operation_wire::FfiWebhook>>,
}

impl From<wire::WebhookListResponse> for FfiWebhookListResponse {
    fn from(value: wire::WebhookListResponse) -> Self {
        Self {
            r#webhooks: value
                .r#webhooks
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

impl From<FfiWebhookListResponse> for wire::WebhookListResponse {
    fn from(value: FfiWebhookListResponse) -> Self {
        Self {
            r#webhooks: value
                .r#webhooks
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

/// Typed `CreateWebhookRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiCreateWebhookRequest {
    /// Backend `channel_id` field.
    pub r#channel_id: String,
    /// Backend `name` field.
    pub r#name: String,
}

impl From<wire::CreateWebhookRequest> for FfiCreateWebhookRequest {
    fn from(value: wire::CreateWebhookRequest) -> Self {
        Self {
            r#channel_id: value.r#channel_id,
            r#name: value.r#name,
        }
    }
}

impl From<FfiCreateWebhookRequest> for wire::CreateWebhookRequest {
    fn from(value: FfiCreateWebhookRequest) -> Self {
        Self {
            r#channel_id: value.r#channel_id,
            r#name: value.r#name,
        }
    }
}

/// Typed `UpdateWebhookIdentityRequest` operation fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiUpdateWebhookIdentityRequest {
    /// Backend `display_name` field.
    pub r#display_name: Option<String>,
    /// Backend `avatar` field.
    pub r#avatar: Option<String>,
    /// Backend `avatar_format` field.
    pub r#avatar_format: Option<String>,
}

impl From<wire::UpdateWebhookIdentityRequest> for FfiUpdateWebhookIdentityRequest {
    fn from(value: wire::UpdateWebhookIdentityRequest) -> Self {
        Self {
            r#display_name: value.r#display_name,
            r#avatar: value.r#avatar,
            r#avatar_format: value.r#avatar_format,
        }
    }
}

impl From<FfiUpdateWebhookIdentityRequest> for wire::UpdateWebhookIdentityRequest {
    fn from(value: FfiUpdateWebhookIdentityRequest) -> Self {
        Self {
            r#display_name: value.r#display_name,
            r#avatar: value.r#avatar,
            r#avatar_format: value.r#avatar_format,
        }
    }
}
