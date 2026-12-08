//! Webhook management and scoped authoring; credentials stay transient and foreign identity stays explicit.

use super::{OperationError, OperationReceipt, Operations, Refresh};
use crate::Generated;
use crate::{CropRect, FixedImage, MessageTarget, OutgoingMessage, StagedAttachment, Uuid};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
pub use papo_api::{
    administration::CreatedWebhook,
    wire::{
        CreateWebhookRequest, ExternalAuthor, UpdateWebhookIdentityRequest, Webhook,
        WebhookListResponse,
    },
};
use papo_api::{
    administration::{StreamedWebhookMessageRequest, WebhookMessageRequest},
    wire::{EmbedInput, Message, UpdateMessageRequest},
};

/// Typed foreign authoring payload. No bridge-user ID is inferred from external identity.
#[derive(Clone, Default)]
pub struct WebhookMessage {
    /// Text supplied verbatim to the backend.
    pub message: OutgoingMessage,
    /// Optional foreign provider identity, never a Papo member identity.
    pub external_author: Option<ExternalAuthor>,
    /// Backend webhook-scoped idempotency identity; the SDK never retries automatically.
    pub external_message_id: Option<String>,
}

impl WebhookMessage {
    fn fields(&self) -> Result<WebhookMessageRequest, OperationError> {
        // These bookkeeping values belong to confirmed ordinary-user sends. Scoped webhook
        // execution neither updates that library nor silently pretends to honor its metadata.
        if self.message.gif.is_some() || !self.message.emoji.is_empty() {
            return Err(OperationError::InvalidInput);
        }
        self.message
            .validate()
            .map_err(|_| OperationError::InvalidInput)?;
        let reply_to = match self.message.reply_to {
            Some(MessageTarget::Remote(id)) => Some(id.to_string()),
            Some(MessageTarget::Local(_)) => return Err(OperationError::InvalidInput),
            None => None,
        };
        let external_author = self
            .external_author
            .as_ref()
            .map(|author| serde_json::to_string(&author))
            .transpose()
            .map_err(|_| OperationError::InvalidInput)?;
        let embeds = if self.message.embeds.is_empty() {
            None
        } else {
            Some(
                serde_json::to_string(&self.message.embeds)
                    .map_err(|_| OperationError::InvalidInput)?,
            )
        };
        let spoilers = self.message.spoiler_indices();
        let spoiler_attachments = (!spoilers.is_empty())
            .then(|| serde_json::to_string(&spoilers))
            .transpose()
            .map_err(|_| OperationError::InvalidInput)?;
        Ok(WebhookMessageRequest {
            content: Some(self.message.content.clone()),
            external_message_id: self.external_message_id.clone(),
            external_author,
            reply_to,
            embeds,
            spoiler_attachments,
            attachments: Vec::new(),
        })
    }
}

impl Operations {
    /// Deletes at most 100 webhooks once each, retaining every item result in input order.
    /// A rejected or ambiguous request is never retried. Reconnect ends admission
    /// for remaining items rather than silently continuing in another generation.
    /// # Errors
    /// Returns `InvalidInput` when the batch exceeds 100 items.
    pub async fn delete_webhooks_batch(
        &self,
        items: Vec<Uuid>,
    ) -> Result<Vec<Result<OperationReceipt<()>, OperationError>>, OperationError> {
        if items.len() > 100 {
            return Err(OperationError::InvalidInput);
        }
        let operations = self.for_batch();
        let mut results = Vec::with_capacity(items.len());
        for webhook in items {
            results.push(operations.delete_webhook(webhook).await);
        }
        Ok(results)
    }

    /// Lists active webhooks after backend management authorization.
    /// # Errors
    /// Returns transport, authorization or stale-generation errors.
    pub async fn webhooks(&self) -> Result<Generated<WebhookListResponse>, OperationError> {
        self.read(|rest| async move { rest.webhooks().await }).await
    }

    /// Creates one webhook. The returned credential has no Debug/Serialize implementation.
    /// Its one-time token is caller-owned secret material; never log or cache it.
    /// # Errors
    /// Returns backend rejection or an ambiguous outcome; no automatic retry occurs.
    pub async fn create_webhook(
        &self,
        request: CreateWebhookRequest,
    ) -> Result<OperationReceipt<CreatedWebhook>, OperationError> {
        self.mutate(
            move |rest| async move { rest.create_webhook(&request).await },
            Refresh::None,
        )
        .await
    }

    /// Updates nickname/avatar without changing webhook ownership or foreign author identity.
    /// Missing fields preserve values; empty nickname/avatar removes that override.
    /// # Errors
    /// Returns backend rejection, stale identity or an ambiguous dispatch outcome.
    pub async fn update_webhook(
        &self,
        webhook: Uuid,
        request: UpdateWebhookIdentityRequest,
    ) -> Result<OperationReceipt<Webhook>, OperationError> {
        let changes_image = request.avatar.is_some();
        let receipt = self
            .mutate(
                move |rest| async move { rest.update_webhook(webhook, &request).await },
                Refresh::None,
            )
            .await?;
        // The backend announces no change to a webhook's image: the held one goes here, so
        // whoever shows it reads the new one (or learns it has none).
        if changes_image {
            let media = &self.session.client.inner.media;
            let avatar = crate::MediaSource::WebhookAvatar { webhook };
            if let Err(error) = media.invalidate_avatar(&self.session, avatar).await {
                crate::media::report_disk_fault(&self.session.client, &error);
            }
        }
        Ok(receipt)
    }

    /// Sets a webhook's image from a picked picture: turned and cropped as asked and saved at
    /// the backend's avatar limits ([`FixedImage::Avatar`]: 512 × 512, two MiB). The backend
    /// announces no change to a webhook's image; this session lets the held one go, so a
    /// fetch of [`crate::MediaSource::WebhookAvatar`] reads the new one.
    /// # Errors
    /// Returns a picture that can't be prepared, else as [`Self::update_webhook`].
    pub async fn update_webhook_image_from_image(
        &self,
        webhook: Uuid,
        source: &StagedAttachment,
        quarter_turns: u8,
        crop: Option<CropRect>,
    ) -> Result<OperationReceipt<Webhook>, OperationError> {
        let upload = self
            .fixed_image(source, FixedImage::Avatar, quarter_turns, crop)
            .await?;
        self.update_webhook(
            webhook,
            UpdateWebhookIdentityRequest {
                display_name: None,
                avatar: Some(BASE64.encode(&upload.bytes)),
                avatar_format: Some(upload.format.label().to_owned()),
            },
        )
        .await
    }

    /// Revokes the scoped credential after server authorization.
    /// # Errors
    /// Returns backend rejection, stale identity or an ambiguous dispatch outcome.
    pub async fn delete_webhook(
        &self,
        webhook: Uuid,
    ) -> Result<OperationReceipt<()>, OperationError> {
        self.mutate(
            move |rest| async move { rest.delete_webhook(webhook).await },
            Refresh::None,
        )
        .await
    }

    /// Sends once with only the supplied scoped credential, never the account bearer.
    /// Foreign identity and authoritative embeds are returned unchanged. This does
    /// not create an ordinary user outgoing operation or grant timeline coverage.
    /// # Errors
    /// Returns invalid input or typed attachment/preparation failure before dispatch; backend
    /// rejection or an ambiguous outcome follows dispatch. Failed sends are never retried.
    pub async fn execute_webhook(
        &self,
        webhook: Uuid,
        token: String,
        request: WebhookMessage,
    ) -> Result<OperationReceipt<Message>, OperationError> {
        request.fields()?;
        let epoch = self.session.inner.epochs.current();
        if self
            .expected_generation
            .is_some_and(|expected| expected != epoch.generation)
        {
            return Err(crate::ClientError::Superseded.into());
        }
        let operations = Self {
            session: self.session.clone(),
            expected_generation: Some(epoch.generation),
        };
        let stop = epoch.cancel.child_token();
        let _abandon = PreparationStop(stop.clone());
        let session = self.session.clone();
        let work_stop = stop.clone();
        let task = session.inner.tasks.token();
        let mut request = request;
        let prepared = self
            .session
            .client
            .dispatch(async move {
                let _task = task;
                session.inner.epochs.validate(epoch.generation)?;
                let work = crate::outgoing::transient_upload::prepare(
                    &session,
                    request.message,
                    &work_stop,
                );
                let prepared = tokio::select! {
                    biased;
                    () = session.inner.root.cancelled() => return Err(crate::ClientError::Closed),
                    () = work_stop.cancelled() => return Err(crate::ClientError::Superseded),
                    result = work => result,
                };
                session.inner.epochs.validate(epoch.generation)?;
                let prepared = match prepared {
                    Ok(prepared) => prepared,
                    Err(crate::outgoing::transient_upload::TransientUploadError::Attachment(
                        crate::OutgoingError::Session(error),
                    )) => return Ok(Err(OperationError::Session(error))),
                    Err(crate::outgoing::transient_upload::TransientUploadError::Attachment(
                        error,
                    )) => return Ok(Err(OperationError::Attachment(error))),
                    Err(crate::outgoing::transient_upload::TransientUploadError::Staging(
                        error,
                    )) => return Ok(Err(OperationError::Staging(error))),
                };
                request.message = prepared.message;
                Ok(Ok((request, prepared.attachments)))
            })
            .await??;
        let (request, attachments) = prepared;
        let fields = request.fields()?;
        operations
            .mutate(
                move |rest| async move {
                    if stop.is_cancelled() {
                        return Err(papo_api::Error::NotDispatched);
                    }
                    // Keep the final staged blobs pinned for the whole upload, even if their
                    // original native tray/draft handles are released concurrently.
                    let _held = request;
                    rest.execute_webhook_streamed(
                        webhook,
                        &token,
                        StreamedWebhookMessageRequest {
                            content: fields.content.as_deref(),
                            external_message_id: fields.external_message_id.as_deref(),
                            external_author: fields.external_author.as_deref(),
                            reply_to: fields.reply_to.as_deref(),
                            embeds: fields.embeds.as_deref(),
                            spoiler_attachments: fields.spoiler_attachments.as_deref(),
                            attachments,
                        },
                    )
                    .await
                },
                Refresh::None,
            )
            .await
    }

    /// Replaces webhook-owned message text/custom embeds with its scoped credential.
    /// The backend enforces webhook ownership; cached member privileges are irrelevant.
    /// # Errors
    /// Returns backend rejection, invalid input or an ambiguous dispatch outcome.
    pub async fn edit_webhook_message(
        &self,
        webhook: Uuid,
        message: Uuid,
        token: String,
        content: String,
        embeds: Option<Vec<EmbedInput>>,
    ) -> Result<OperationReceipt<Message>, OperationError> {
        let checked = OutgoingMessage {
            content: content.clone(),
            ..OutgoingMessage::default()
        };
        checked
            .validate()
            .map_err(|_| OperationError::InvalidInput)?;
        let request = UpdateMessageRequest { content, embeds };
        self.mutate(
            move |rest| async move {
                rest.edit_webhook_message(webhook, message, &token, &request)
                    .await
            },
            Refresh::None,
        )
        .await
    }

    /// Deletes only a message owned by the authenticated webhook.
    /// # Errors
    /// Returns backend rejection, stale identity or an ambiguous dispatch outcome.
    pub async fn delete_webhook_message(
        &self,
        webhook: Uuid,
        message: Uuid,
        token: String,
    ) -> Result<OperationReceipt<()>, OperationError> {
        self.mutate(
            move |rest| async move { rest.delete_webhook_message(webhook, message, &token).await },
            Refresh::None,
        )
        .await
    }
}

struct PreparationStop(tokio_util::sync::CancellationToken);
impl Drop for PreparationStop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

#[cfg(test)]
mod tests {
    //! Pure authoring tests; backend permission/ownership checks remain authoritative.
    use super::*;

    #[test]
    fn webhook_does_not_silently_drop_ordinary_message_bookkeeping() {
        for message in [
            OutgoingMessage {
                emoji: vec!["🙂".into()],
                ..Default::default()
            },
            OutgoingMessage {
                gif: Some(crate::Gif::default()),
                ..Default::default()
            },
        ] {
            let request = WebhookMessage {
                message,
                ..Default::default()
            };
            assert!(matches!(
                request.fields(),
                Err(OperationError::InvalidInput)
            ));
        }
    }

    #[test]
    fn local_dependency_cannot_escape_into_webhook_authoring() {
        let request = WebhookMessage {
            message: OutgoingMessage {
                reply_to: Some(MessageTarget::Local(Uuid::nil())),
                ..OutgoingMessage::default()
            },
            ..WebhookMessage::default()
        };
        assert!(matches!(
            request.fields(),
            Err(OperationError::InvalidInput)
        ));
    }

    #[test]
    fn a_webhook_message_sends_its_spoilers_by_index() {
        let message = |spoiler: bool| WebhookMessage {
            message: OutgoingMessage {
                content: "files".into(),
                attachments: vec![
                    crate::OutgoingAttachment::from_bytes("a.png", vec![1]),
                    crate::OutgoingAttachment::from_bytes("b.png", vec![2]).with_spoiler(spoiler),
                ],
                ..OutgoingMessage::default()
            },
            ..WebhookMessage::default()
        };
        let request = message(true).fields().unwrap();
        assert_eq!(request.spoiler_attachments.as_deref(), Some("[1]"));
        assert!(
            request.attachments.is_empty(),
            "metadata never copies file bytes"
        );
        assert_eq!(message(false).fields().unwrap().spoiler_attachments, None);
    }

    #[test]
    fn foreign_identity_remains_explicit_and_attachment_names_are_validated() {
        let author = ExternalAuthor {
            source: Some("fixture".into()),
            id: Some("foreign".into()),
            ..ExternalAuthor::default()
        };
        let request = WebhookMessage {
            external_author: Some(author),
            ..WebhookMessage::default()
        }
        .fields()
        .unwrap();
        let author: ExternalAuthor =
            serde_json::from_str(request.external_author.as_deref().unwrap()).unwrap();
        assert_eq!(author.id.as_deref(), Some("foreign"));
        let request = WebhookMessage {
            message: OutgoingMessage {
                attachments: vec![crate::OutgoingAttachment::from_bytes("../private", vec![])],
                ..OutgoingMessage::default()
            },
            ..WebhookMessage::default()
        };
        assert!(matches!(
            request.fields(),
            Err(OperationError::InvalidInput)
        ));
    }
}
