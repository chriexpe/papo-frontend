//! Owns acknowledged server configuration changes; authorization and validation remain on the server.

use super::{OperationError, OperationReceipt, Operations, Refresh};
use crate::{CropRect, FixedImage, StagedAttachment};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
pub use papo_api::wire::{PatchServerRequest, ReplaceServerRequest, Server};

impl Operations {
    /// Changes only supplied server settings. A refresh failure is an accepted receipt warning.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn patch_server(
        &self,
        request: PatchServerRequest,
    ) -> Result<OperationReceipt<Server>, OperationError> {
        self.mutate(
            move |rest| async move { rest.patch_server(&request).await },
            Refresh::Server,
        )
        .await
    }

    /// Turns, crops, scales (512 × 512, covering) and sets a staged picture as the server's
    /// image, leaving every other server setting as it is. Re-encoding and limits are those of
    /// [`Self::update_avatar_from_image`].
    /// # Errors
    /// Returns [`OperationError::Image`] when the picture cannot be prepared (nothing is sent),
    /// otherwise as [`Self::patch_server`].
    pub async fn update_server_image_from_image(
        &self,
        source: &StagedAttachment,
        quarter_turns: u8,
        crop: Option<CropRect>,
    ) -> Result<OperationReceipt<Server>, OperationError> {
        let upload = self
            .fixed_image(source, FixedImage::ServerIcon, quarter_turns, crop)
            .await?;
        self.patch_server(PatchServerRequest {
            icon_blob: Some(BASE64.encode(&upload.bytes)),
            icon_format: Some(upload.format.label().to_owned()),
            ..PatchServerRequest::default()
        })
        .await
    }

    /// Replaces all backend server settings, including password, visibility and icon.
    /// # Errors
    /// Returns a typed rejection, unavailable session or ambiguous dispatch outcome.
    pub async fn replace_server(
        &self,
        request: ReplaceServerRequest,
    ) -> Result<OperationReceipt<Server>, OperationError> {
        self.mutate(
            move |rest| async move { rest.replace_server(&request).await },
            Refresh::Server,
        )
        .await
    }
}
