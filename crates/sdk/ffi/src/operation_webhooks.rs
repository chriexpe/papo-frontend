//! Scoped webhook authoring; credentials are redacted and native source handles stay in SDK staging.

use crate::{
    attachment_edit::FfiCropRect,
    attachments::FfiStagedAttachment,
    identity::parse_uuid,
    message::FfiMessage,
    message_fields::FfiExternalAuthor,
    operation_administration::secret_text,
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operation_wire::{FfiCreateWebhookRequest, FfiUpdateWebhookIdentityRequest, FfiWebhook},
    operations::FfiOperations,
    outgoing_embed::FfiEmbedInput,
    outgoing_payload::FfiOutgoingAttachment,
    secret::SecretBytes,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Acknowledged webhook creation with a one-time caller-owned credential.
#[derive(Clone, uniffi::Record)]
pub struct FfiCreatedWebhook {
    /// Non-secret webhook identity and ownership metadata.
    pub webhook: FfiWebhook,
    /// Scoped credential; it must not be logged or stored as ordinary metadata.
    pub token: SecretBytes,
}
impl From<sdk::operations::webhooks::CreatedWebhook> for FfiCreatedWebhook {
    fn from(value: sdk::operations::webhooks::CreatedWebhook) -> Self {
        Self {
            webhook: value.webhook.into(),
            token: SecretBytes(value.token.into_bytes()),
        }
    }
}
/// Typed scoped-webhook message; original attachment capabilities retain staging/account evidence.
#[derive(Clone, uniffi::Record)]
pub struct FfiWebhookMessage {
    /// Authored message text.
    pub content: String,
    /// Backend message UUID to reply to; local outgoing operation IDs are not accepted.
    pub reply_to: Option<String>,
    /// Authored rich embeds, preserving exact attachment references.
    pub embeds: Vec<FfiEmbedInput>,
    /// Pending, staged or prepared SDK attachment handles with their explicit edit intent.
    pub attachments: Vec<FfiOutgoingAttachment>,
    /// Foreign source identity, independent of Papo account/member identity.
    pub external_author: Option<FfiExternalAuthor>,
    /// Verbatim external message identity, with no client-side deduplication inference.
    pub external_message_id: Option<String>,
}
impl From<FfiExternalAuthor> for sdk::ExternalAuthor {
    fn from(value: FfiExternalAuthor) -> Self {
        Self {
            source: value.source,
            id: value.id,
            name: value.name,
            avatar_url: value.avatar_url,
            profile_url: value.profile_url,
        }
    }
}
impl TryFrom<FfiWebhookMessage> for sdk::operations::webhooks::WebhookMessage {
    type Error = FfiOperationError;
    fn try_from(value: FfiWebhookMessage) -> Result<Self, Self::Error> {
        Ok(Self {
            message: sdk::OutgoingMessage {
                content: value.content,
                reply_to: value
                    .reply_to
                    .as_deref()
                    .map(parse_uuid)
                    .transpose()?
                    .map(sdk::MessageTarget::Remote),
                embeds: value.embeds.into_iter().map(Into::into).collect(),
                attachments: value
                    .attachments
                    .into_iter()
                    .map(TryInto::try_into)
                    .collect::<Result<_, _>>()?,
                ..sdk::OutgoingMessage::default()
            },
            external_author: value.external_author.map(Into::into),
            external_message_id: value.external_message_id,
        })
    }
}
#[uniffi::export]
impl FfiOperations {
    /// Lists active webhooks after backend management authorization.
    /// # Errors
    /// Returns transport, authorization or stale-generation errors.
    pub async fn webhooks(&self) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.read(self.inner.webhooks().await?, |value| {
            FfiOperationValue::Webhooks {
                value: value.into(),
            }
        }))
    }
    /// Creates one webhook. The returned credential has no Debug/Serialize implementation.
    /// Its one-time token is caller-owned secret material; never log or cache it.
    /// # Errors
    /// Returns backend rejection or an ambiguous outcome; no automatic retry occurs.
    pub async fn create_webhook(
        &self,
        request: FfiCreateWebhookRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(
            self.ack(self.inner.create_webhook(request.into()).await?, |value| {
                FfiOperationValue::CreatedWebhook {
                    value: value.into(),
                }
            }),
        )
    }
    /// Updates nickname/avatar without changing webhook ownership or foreign author identity.
    /// Missing fields preserve values; empty nickname/avatar removes that override.
    /// # Errors
    /// Returns backend rejection, stale identity or an ambiguous dispatch outcome.
    pub async fn update_webhook(
        &self,
        webhook_id: String,
        request: FfiUpdateWebhookIdentityRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .update_webhook(parse_uuid(&webhook_id)?, request.into())
                .await?,
            |value| FfiOperationValue::Webhook {
                value: value.into(),
            },
        ))
    }
    /// Prepares a staged image through the SDK avatar path and updates this webhook's identity.
    /// # Errors
    /// Returns source/preparation failure before dispatch, or typed backend/uncertain outcome.
    pub async fn update_webhook_image(
        &self,
        webhook_id: String,
        source: Arc<FfiStagedAttachment>,
        quarter_turns: u8,
        crop: Option<FfiCropRect>,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        let source = source.capture()?;
        Ok(self.ack(
            self.inner
                .update_webhook_image_from_image(
                    parse_uuid(&webhook_id)?,
                    &source,
                    quarter_turns,
                    crop.map(Into::into),
                )
                .await?,
            |value| FfiOperationValue::Webhook {
                value: value.into(),
            },
        ))
    }
    /// Revokes the scoped credential after server authorization.
    /// # Errors
    /// Returns backend rejection, stale identity or an ambiguous dispatch outcome.
    pub async fn delete_webhook(
        &self,
        webhook_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner.delete_webhook(parse_uuid(&webhook_id)?).await?,
            |()| FfiOperationValue::Empty,
        ))
    }
    /// Sends once with only the supplied scoped credential, never the account bearer.
    /// Foreign identity and authoritative embeds are returned unchanged. This does
    /// not create an ordinary user outgoing operation or grant timeline coverage.
    /// # Errors
    /// Returns invalid input or typed attachment/preparation failure before dispatch; backend
    /// rejection or an ambiguous outcome follows dispatch. Failed sends are never retried.
    pub async fn execute_webhook(
        &self,
        webhook_id: String,
        token: SecretBytes,
        request: FfiWebhookMessage,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .execute_webhook(
                    parse_uuid(&webhook_id)?,
                    secret_text(token)?,
                    request.try_into()?,
                )
                .await?,
            |value| FfiOperationValue::Message {
                value: FfiMessage::from_arc(Arc::new(value)),
            },
        ))
    }
    /// Replaces webhook-owned message text/custom embeds with its scoped credential.
    /// The backend enforces webhook ownership; cached member privileges are irrelevant.
    /// # Errors
    /// Returns backend rejection, invalid input or an ambiguous dispatch outcome.
    pub async fn edit_webhook_message(
        &self,
        webhook_id: String,
        message_id: String,
        token: SecretBytes,
        content: String,
        embeds: Option<Vec<FfiEmbedInput>>,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        let embeds = embeds.map(|values| values.into_iter().map(Into::into).collect());
        Ok(self.ack(
            self.inner
                .edit_webhook_message(
                    parse_uuid(&webhook_id)?,
                    parse_uuid(&message_id)?,
                    secret_text(token)?,
                    content,
                    embeds,
                )
                .await?,
            |value| FfiOperationValue::Message {
                value: FfiMessage::from_arc(Arc::new(value)),
            },
        ))
    }
    /// Deletes only a message owned by the authenticated webhook.
    /// # Errors
    /// Returns backend rejection, stale identity or an ambiguous dispatch outcome.
    pub async fn delete_webhook_message(
        &self,
        webhook_id: String,
        message_id: String,
        token: SecretBytes,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .delete_webhook_message(
                    parse_uuid(&webhook_id)?,
                    parse_uuid(&message_id)?,
                    secret_text(token)?,
                )
                .await?,
            |()| FfiOperationValue::Empty,
        ))
    }
}
