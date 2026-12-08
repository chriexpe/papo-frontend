//! Sticker management reuses shared image preparation and catalog publication.

use crate::{
    attachment_edit::FfiCropRect,
    attachments::FfiStagedAttachment,
    identity::parse_uuid,
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operation_wire::FfiCreateEmojiRequest,
    operations::FfiOperations,
};
use std::sync::Arc;
#[uniffi::export]
impl FfiOperations {
    /// Uploads an encoded static/animated GIF, JPEG, PNG or WebP once, then adds it to the
    /// catalog from the answer, image and all, so it shows at once. The `emoji_created` the
    /// backend sends for it then lists nothing: the catalog already names it.
    /// The backend validates the 256 KiB decoded limit, dimensions, magic bytes,
    /// name uniqueness and manage-server permission. No rename endpoint exists.
    /// # Errors
    /// Returns backend rejection, stale account or an ambiguous dispatch outcome.
    pub async fn create_emoji(
        &self,
        request: FfiCreateEmojiRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.create_emoji(request.into()).await?, |value| {
                FfiOperationValue::Emoji {
                    value: value.into(),
                }
            }),
        )
    }
    /// Uploads a picked picture as emoji `name`: a GIF the backend takes as it is goes unchanged,
    /// its animation kept; any other picture is turned and cropped as asked and saved as a
    /// 320 × 320 PNG (`FixedImage::Emoji`). Then lists the catalog again.
    /// # Errors
    /// Returns `OperationError::Image` for a picture that can't become an emoji (an animated
    /// GIF past 512 px or 256 KiB, an animated WebP), else as `Self::create_emoji`.
    pub async fn create_emoji_from_image(
        &self,
        name: String,
        source: Arc<FfiStagedAttachment>,
        quarter_turns: u8,
        crop: Option<FfiCropRect>,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        let source = source.capture()?;
        Ok(self.ack(
            self.inner
                .create_emoji_from_image(name, &source, quarter_turns, crop.map(Into::into))
                .await?,
            |value| FfiOperationValue::Emoji {
                value: value.into(),
            },
        ))
    }
    /// Deletes one server sticker after backend author/owner/manage-server checks, then takes it
    /// out of the catalog (also when the backend says it was already gone); an outcome that
    /// isn't known lists the catalog again. Client-owned confirmation occurs before calling
    /// this method.
    /// # Errors
    /// Returns backend rejection, stale account or an ambiguous dispatch outcome.
    pub async fn delete_emoji(
        &self,
        emoji_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner.delete_emoji(parse_uuid(&emoji_id)?).await?,
            |()| FfiOperationValue::Empty,
        ))
    }
}
