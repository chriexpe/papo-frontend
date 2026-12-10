//! Thin exposure of existing shared administration field and target capability decisions.

use papo_sdk_ui as ui;

/// One existing shared administration field, independent of the native screen hierarchy.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiAdministrationText {
    /// Server name.
    ServerName,
    /// Channel or category name.
    ChannelName,
    /// Channel topic.
    ChannelTopic,
    /// Role name.
    RoleName,
    /// Role colour.
    RoleColour,
    /// Webhook label.
    WebhookName,
    /// Webhook display name.
    WebhookDisplayName,
}

impl From<FfiAdministrationText> for ui::AdministrationText {
    fn from(value: FfiAdministrationText) -> Self {
        match value {
            FfiAdministrationText::ServerName => Self::ServerName,
            FfiAdministrationText::ChannelName => Self::ChannelName,
            FfiAdministrationText::ChannelTopic => Self::ChannelTopic,
            FfiAdministrationText::RoleName => Self::RoleName,
            FfiAdministrationText::RoleColour => Self::RoleColour,
            FfiAdministrationText::WebhookName => Self::WebhookName,
            FfiAdministrationText::WebhookDisplayName => Self::WebhookDisplayName,
        }
    }
}

/// Whether the existing shared field admission permits submitting this text.
#[uniffi::export]
#[must_use]
pub fn administration_text_accepts(field: FfiAdministrationText, text: &str) -> bool {
    ui::AdministrationText::from(field).accepts(text)
}

/// The existing shared normalized submission, absent when the field is invalid.
#[uniffi::export]
#[must_use]
pub fn administration_text_value(field: FfiAdministrationText, text: &str) -> Option<String> {
    ui::AdministrationText::from(field).submission(text)
}

/// Existing shared server moderation affordance. Unknown owner evidence stays unavailable.
#[uniffi::export]
#[must_use]
pub fn server_can_ban(
    capabilities: &crate::capabilities::FfiServerCapabilities,
    target_is_owner: Option<bool>,
) -> Option<bool> {
    target_is_owner.map(|owner| {
        ui::ServerCapabilities {
            manage_server: capabilities.manage_server,
            manage_channels: capabilities.manage_channels,
            manage_roles: capabilities.manage_roles,
            manage_webhooks: capabilities.manage_webhooks,
            ban_nonowner: capabilities.ban_nonowner,
            reset_other_password: capabilities.reset_other_password,
        }
        .can_ban(owner)
    })
}

/// The already shared password admission, with an explicitly redacted foreign input.
#[uniffi::export]
#[must_use]
pub fn administration_password_accepts(password: crate::secret::SecretBytes) -> bool {
    crate::operation_administration::secret_text(password)
        .is_ok_and(|value| ui::sdk::operations::password::password_rules_met(&value))
}
