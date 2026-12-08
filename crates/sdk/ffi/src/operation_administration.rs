//! Server configuration translation with redacted secret fields and SDK-owned image preparation.

use crate::{
    attachment_edit::FfiCropRect,
    attachments::FfiStagedAttachment,
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operations::FfiOperations,
    secret::SecretBytes,
};
use papo_sdk_ui::sdk::operations::administration as sdk;
use std::sync::Arc;

/// Partial server settings; fields absent from this request preserve their current values.
#[derive(Clone, uniffi::Record)]
pub struct FfiPatchServerRequest {
    /// Replacement server name.
    pub name: Option<String>,
    /// Explicit backend-encoded icon bytes.
    pub icon_blob: Option<String>,
    /// Format label for the replacement icon.
    pub icon_format: Option<String>,
    /// UTF-8 shared-server password input, excluded from ordinary formatting.
    pub password: Option<SecretBytes>,
    /// Requested public-access setting.
    pub public: Option<bool>,
}
/// Complete server settings replacement; the backend validates all supplied fields.
#[derive(Clone, uniffi::Record)]
pub struct FfiReplaceServerRequest {
    /// Replacement server name.
    pub name: String,
    /// Explicit backend-encoded icon bytes.
    pub icon_blob: String,
    /// Format label for the replacement icon.
    pub icon_format: String,
    /// UTF-8 shared-server password input, excluded from ordinary formatting.
    pub password: SecretBytes,
    /// Requested public-access setting.
    pub public: bool,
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
    pub async fn patch_server(
        &self,
        request: FfiPatchServerRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        let request = sdk::PatchServerRequest {
            name: request.name,
            icon_blob: request.icon_blob,
            icon_format: request.icon_format,
            password: request.password.map(secret_text).transpose()?,
            public: request.public,
        };
        Ok(self.ack(self.inner.patch_server(request).await?, |value| {
            FfiOperationValue::Server {
                value: value.into(),
            }
        }))
    }
    /// Replaces all backend server settings, including password, visibility and icon.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn replace_server(
        &self,
        request: FfiReplaceServerRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        let request = sdk::ReplaceServerRequest {
            name: request.name,
            icon_blob: request.icon_blob,
            icon_format: request.icon_format,
            password: secret_text(request.password)?,
            public: request.public,
        };
        Ok(
            self.ack(self.inner.replace_server(request).await?, |value| {
                FfiOperationValue::Server {
                    value: value.into(),
                }
            }),
        )
    }
    /// Turns, crops and encodes the original staged image through the shared SDK server-icon path.
    /// # Errors
    /// Returns source/preparation failure before dispatch, or a typed rejection/uncertain outcome.
    pub async fn update_server_image(
        &self,
        source: Arc<FfiStagedAttachment>,
        quarter_turns: u8,
        crop: Option<FfiCropRect>,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        let source = source.capture()?;
        Ok(self.ack(
            self.inner
                .update_server_image_from_image(&source, quarter_turns, crop.map(Into::into))
                .await?,
            |value| FfiOperationValue::Server {
                value: value.into(),
            },
        ))
    }
}
