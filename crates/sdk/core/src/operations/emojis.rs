//! Server sticker upload/deletion; decoding, cropping and metadata paging belong to media/clients.

pub use papo_api::wire::{CreateEmojiRequest, Emoji};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;

use super::{OperationError, OperationReceipt, Operations, Refresh, RefreshFault, RefreshStatus};
use crate::{
    ClientError, CropRect, CustomEmoji, EmojiCatalogError, FixedImage, StagedAttachment, Uuid,
};

impl Operations {
    /// Deletes at most 100 emojis once each, retaining every item result in input order, then
    /// takes the deleted ones (and those already gone) out of the catalog once; an outcome that
    /// isn't known lists the catalog again.
    /// A rejected or ambiguous request is never retried. Reconnect ends admission
    /// for remaining items rather than silently continuing in another generation.
    /// # Errors
    /// Returns `InvalidInput` when the batch exceeds 100 items.
    pub async fn delete_emojis_batch(
        &self,
        items: Vec<Uuid>,
    ) -> Result<Vec<Result<OperationReceipt<()>, OperationError>>, OperationError> {
        if items.len() > 100 {
            return Err(OperationError::InvalidInput);
        }
        let operations = self.for_batch();
        let mut results = Vec::with_capacity(items.len());
        let mut gone = Vec::new();
        let mut unsure = false;
        for emoji in items {
            let result = operations.delete_raw(emoji).await;
            match &result {
                Ok(_) => gone.push(emoji),
                Err(error) if already_gone(error) => gone.push(emoji),
                Err(OperationError::Unknown(_)) => unsure = true,
                Err(_) => {}
            }
            results.push(result);
        }
        // The deletions stand whether or not the catalog follows: the next connection lists.
        let _ = self.catalog_after_deletes(&gone, unsure).await;
        Ok(results)
    }

    /// Uploads an encoded static/animated GIF, JPEG, PNG or WebP once, then adds it to the
    /// catalog from the answer, image and all, so it shows at once. The `emoji_created` the
    /// backend sends for it then lists nothing: the catalog already names it.
    /// The backend validates the 256 KiB decoded limit, dimensions, magic bytes,
    /// name uniqueness and manage-server permission. No rename endpoint exists.
    /// # Errors
    /// Returns backend rejection, stale account or an ambiguous dispatch outcome.
    pub async fn create_emoji(
        &self,
        request: CreateEmojiRequest,
    ) -> Result<OperationReceipt<Emoji>, OperationError> {
        // Its `emoji_created` may come before the answer: it waits for the patch below.
        let _creating = crate::emoji_catalog::refresh::creating(&self.session).await;
        let mut receipt = self
            .mutate(
                move |rest| async move { rest.create_emoji(&request).await },
                Refresh::None,
            )
            .await?;
        // The answer carries the emoji's image: it joins the catalog without listing again.
        let added = async {
            let kept = self
                .session
                .media()
                .install_emoji(receipt.value.clone())
                .await?;
            let emoji = CustomEmoji {
                id: kept.id,
                name: kept.name,
                format: kept.format,
                created_at: kept.created_at,
            };
            crate::emoji_catalog::refresh::add(&self.session, emoji).await
        };
        receipt.refresh = catalog_status(&added.await);
        Ok(receipt)
    }

    /// Uploads a picked picture as emoji `name`: a GIF the backend takes as it is goes unchanged,
    /// its animation kept; any other picture is turned and cropped as asked and saved as a
    /// 320 × 320 PNG ([`FixedImage::Emoji`]). Then lists the catalog again.
    /// # Errors
    /// Returns [`OperationError::Image`] for a picture that can't become an emoji (an animated
    /// GIF past 512 px or 256 KiB, an animated WebP), else as [`Self::create_emoji`].
    pub async fn create_emoji_from_image(
        &self,
        name: String,
        source: &StagedAttachment,
        quarter_turns: u8,
        crop: Option<CropRect>,
    ) -> Result<OperationReceipt<Emoji>, OperationError> {
        let upload = self
            .fixed_image(source, FixedImage::Emoji, quarter_turns, crop)
            .await?;
        self.create_emoji(CreateEmojiRequest {
            name,
            image_blob: BASE64.encode(&upload.bytes),
            format: upload.format.label().to_owned(),
        })
        .await
    }

    /// Deletes one server sticker after backend author/owner/manage-server checks, then takes it
    /// out of the catalog (also when the backend says it was already gone); an outcome that
    /// isn't known lists the catalog again. Client-owned confirmation occurs before calling
    /// this method.
    /// # Errors
    /// Returns backend rejection, stale account or an ambiguous dispatch outcome.
    pub async fn delete_emoji(&self, emoji: Uuid) -> Result<OperationReceipt<()>, OperationError> {
        let result = self.delete_raw(emoji).await;
        let status = match &result {
            Ok(_) => self.catalog_after_deletes(&[emoji], false).await,
            // Gone already: the catalog follows, and the caller still hears the rejection.
            Err(error) if already_gone(error) => self.catalog_after_deletes(&[emoji], false).await,
            Err(OperationError::Unknown(_)) => self.catalog_after_deletes(&[], true).await,
            Err(_) => return result,
        };
        result.map(|mut receipt| {
            receipt.refresh = status;
            receipt
        })
    }

    async fn delete_raw(&self, emoji: Uuid) -> Result<OperationReceipt<()>, OperationError> {
        self.mutate(
            move |rest| async move { rest.delete_emoji(emoji).await },
            Refresh::None,
        )
        .await
    }

    /// The catalog after deletes: `gone` taken out (deleted, or found already gone), or listed
    /// again when an outcome isn't known (`unsure`).
    async fn catalog_after_deletes(&self, gone: &[Uuid], unsure: bool) -> RefreshStatus {
        let result = if unsure {
            crate::emoji_catalog::refresh::relist(&self.session).await
        } else if gone.is_empty() {
            return RefreshStatus::NotRequired;
        } else {
            crate::emoji_catalog::refresh::remove(&self.session, gone).await
        };
        catalog_status(&result)
    }
}

/// Whether a delete's rejection says the emoji was gone already (the backend's 404).
fn already_gone(error: &OperationError) -> bool {
    match error {
        OperationError::NotFound => true,
        OperationError::Session(ClientError::Api(
            papo_api::Error::Problem { status, .. } | papo_api::Error::Http { status },
        )) => *status == 404,
        _ => false,
    }
}

/// What a catalog change after an emoji operation reports on its receipt.
fn catalog_status(result: &Result<(), EmojiCatalogError>) -> RefreshStatus {
    match result {
        Ok(()) => RefreshStatus::Updated,
        Err(EmojiCatalogError::Storage(_)) => RefreshStatus::Warning(RefreshFault::Cache),
        Err(EmojiCatalogError::Session(ClientError::Closed)) => {
            RefreshStatus::Warning(RefreshFault::Closed)
        }
        Err(EmojiCatalogError::Session(ClientError::Superseded)) => {
            RefreshStatus::Warning(RefreshFault::Superseded)
        }
        Err(_) => RefreshStatus::Warning(RefreshFault::Request),
    }
}
