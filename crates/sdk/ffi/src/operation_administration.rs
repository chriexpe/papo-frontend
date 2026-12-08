//! Server configuration translation with redacted secret fields and SDK-owned image preparation.

use std::sync::Arc;
use papo_sdk_ui::sdk::operations::administration as sdk;
use crate::{attachment_edit::FfiCropRect, attachments::FfiStagedAttachment, operation_result::*, operations::FfiOperations, secret::SecretBytes};

#[derive(Clone, uniffi::Record)]
pub struct FfiPatchServerRequest {
    pub name: Option<String>, pub icon_blob: Option<String>, pub icon_format: Option<String>,
    pub password: Option<SecretBytes>, pub public: Option<bool>,
}
#[derive(Clone, uniffi::Record)]
pub struct FfiReplaceServerRequest {
    pub name: String, pub icon_blob: String, pub icon_format: String,
    pub password: SecretBytes, pub public: bool,
}
/// Decode explicit secret input without including its bytes in diagnostics.
pub(crate) fn secret_text(value: SecretBytes) -> Result<String, FfiOperationError> {
    String::from_utf8(value.0).map_err(|_| FfiOperationError::InvalidInput)
}
#[uniffi::export]
impl FfiOperations {
    /// Changes only supplied server settings. A refresh failure is an accepted receipt warning.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn patch_server(&self, request: FfiPatchServerRequest) -> Result<FfiOperationResult, FfiOperationError> {
        let request = sdk::PatchServerRequest { name: request.name, icon_blob: request.icon_blob, icon_format: request.icon_format, password: request.password.map(secret_text).transpose()?, public: request.public };
        Ok(self.ack(self.inner.patch_server(request).await?, |value| FfiOperationValue::Server { value: value.into() }))
    }
    /// Replaces all backend server settings, including password, visibility and icon.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn replace_server(&self, request: FfiReplaceServerRequest) -> Result<FfiOperationResult, FfiOperationError> {
        let request = sdk::ReplaceServerRequest { name: request.name, icon_blob: request.icon_blob, icon_format: request.icon_format, password: secret_text(request.password)?, public: request.public };
        Ok(self.ack(self.inner.replace_server(request).await?, |value| FfiOperationValue::Server { value: value.into() }))
    }
    pub async fn update_server_image(&self, source: Arc<FfiStagedAttachment>, quarter_turns: u8, crop: Option<FfiCropRect>) -> Result<FfiOperationResult, FfiOperationError> {
        let source = source.capture()?;
        Ok(self.ack(self.inner.update_server_image_from_image(&source, quarter_turns, crop.map(Into::into)).await?, |value| FfiOperationValue::Server { value: value.into() }))
    }
}
