//! Owns webhook management and bearer-scoped message calls; token storage belongs to callers.

use crate::{
    Error, RestClient, StreamedMessageAttachment, Uuid, routes,
    wire::{
        CreateWebhookRequest, Message, UpdateMessageRequest, UpdateWebhookIdentityRequest, Webhook,
        WebhookListResponse,
    },
};
/// One-time creation response. The token is not returned by listing or updating.
#[derive(Clone, serde::Deserialize)]
pub struct CreatedWebhook {
    /// The created webhook fields.
    #[serde(flatten)]
    pub webhook: Webhook,
    /// The one-time scoped credential; never log or persist it as ordinary data.
    pub token: String,
}

/// One attachment for a webhook multipart message.
#[derive(Clone)]
pub struct WebhookAttachment {
    /// Filename sent to the backend.
    pub filename: String,
    /// File bytes.
    pub bytes: Vec<u8>,
}

/// Multipart fields for a webhook message. JSON fields contain serialized backend objects.
#[derive(Clone, Default)]
pub struct WebhookMessageRequest {
    /// Optional message text.
    pub content: Option<String>,
    /// Optional idempotency key scoped by the webhook.
    pub external_message_id: Option<String>,
    /// Serialized external author object.
    pub external_author: Option<String>,
    /// Optional reply target UUID.
    pub reply_to: Option<String>,
    /// Serialized array of embed inputs.
    pub embeds: Option<String>,
    /// JSON array of the 0-based `attachments` indices sent as spoilers.
    pub spoiler_attachments: Option<String>,
    /// Files with their original names.
    pub attachments: Vec<WebhookAttachment>,
}

/// One consumed webhook multipart attempt with incremental attachment byte sources.
/// Scoped credentials stay outside this structure and are never included in diagnostics.
pub struct StreamedWebhookMessageRequest<'a> {
    /// Optional message text, unchanged.
    pub content: Option<&'a str>,
    /// Webhook-scoped idempotency identity, without an automatic retry policy.
    pub external_message_id: Option<&'a str>,
    /// Serialized external author object.
    pub external_author: Option<&'a str>,
    /// Exact backend reply identity.
    pub reply_to: Option<&'a str>,
    /// Serialized authoritative custom embed inputs.
    pub embeds: Option<&'a str>,
    /// Serialized zero-based attachment indices, in the final multipart order.
    pub spoiler_attachments: Option<&'a str>,
    /// Files streamed once with their final names and exact byte lengths.
    pub attachments: Vec<StreamedMessageAttachment>,
}

impl RestClient {
    /// Creates a webhook and returns its credential once.
    /// # Errors
    /// Returns transport, backend or decoding failures.
    pub async fn create_webhook(
        &self,
        request: &CreateWebhookRequest,
    ) -> Result<CreatedWebhook, Error> {
        self.post(&routes::POST_WEBHOOKS, &[], request).await
    }

    /// Lists active webhooks.
    /// # Errors
    /// Returns transport, backend or decoding failures.
    pub async fn webhooks(&self) -> Result<WebhookListResponse, Error> {
        self.json(self.route_request(&routes::GET_WEBHOOKS, &[])?)
            .await
    }

    /// Updates the persistent identity of a webhook.
    /// # Errors
    /// Returns transport, backend or decoding failures.
    pub async fn update_webhook(
        &self,
        webhook: Uuid,
        request: &UpdateWebhookIdentityRequest,
    ) -> Result<Webhook, Error> {
        self.json(
            self.route_request(&routes::PATCH_WEBHOOKS_WEBHOOK_ID, &[webhook.to_string()])?
                .json(request),
        )
        .await
    }

    /// Revokes a webhook.
    /// # Errors
    /// Returns transport or backend rejection.
    pub async fn delete_webhook(&self, webhook: Uuid) -> Result<(), Error> {
        self.response(
            self.route_request(&routes::DELETE_WEBHOOKS_WEBHOOK_ID, &[webhook.to_string()])?,
        )
        .await
        .map(|_| ())
    }

    /// Sends a webhook message with only its scoped bearer credential. No retry is performed.
    /// # Errors
    /// Returns transport, backend or decoding failures.
    pub async fn execute_webhook(
        &self,
        webhook: Uuid,
        token: &str,
        request: &WebhookMessageRequest,
    ) -> Result<Message, Error> {
        let attachments = request
            .attachments
            .iter()
            .map(|attachment| {
                let bytes = bytes::Bytes::copy_from_slice(&attachment.bytes);
                StreamedMessageAttachment {
                    filename: attachment.filename.clone(),
                    size_bytes: bytes.len() as u64,
                    stream: Box::pin(futures_util::stream::once(std::future::ready(Ok(bytes)))),
                }
            })
            .collect();
        self.execute_webhook_streamed(
            webhook,
            token,
            StreamedWebhookMessageRequest {
                content: request.content.as_deref(),
                external_message_id: request.external_message_id.as_deref(),
                external_author: request.external_author.as_deref(),
                reply_to: request.reply_to.as_deref(),
                embeds: request.embeds.as_deref(),
                spoiler_attachments: request.spoiler_attachments.as_deref(),
                attachments,
            },
        )
        .await
    }

    /// Sends a single streamed webhook request using only its supplied scoped bearer token.
    /// File data remains incremental; this does not retry or create a user-message operation.
    /// # Errors
    /// Returns transport, backend or decoding failures, as the in-memory counterpart does.
    pub async fn execute_webhook_streamed(
        &self,
        webhook: Uuid,
        token: &str,
        request: StreamedWebhookMessageRequest<'_>,
    ) -> Result<Message, Error> {
        let mut form = reqwest::multipart::Form::new();
        for (name, value) in [
            ("content", request.content),
            ("external_message_id", request.external_message_id),
            ("external_author", request.external_author),
            ("reply_to", request.reply_to),
            ("embeds", request.embeds),
            ("spoiler_attachments", request.spoiler_attachments),
        ] {
            if let Some(value) = value {
                form = form.text(name, value.to_owned());
            }
        }
        for attachment in request.attachments {
            form = form.part(
                "attachments",
                reqwest::multipart::Part::stream_with_length(
                    reqwest::Body::wrap_stream(attachment.stream),
                    attachment.size_bytes,
                )
                .file_name(attachment.filename),
            );
        }
        self.anonymous_json(
            self.anonymous_route_request(
                &routes::POST_WEBHOOKS_WEBHOOK_ID_MESSAGES,
                &[webhook.to_string()],
            )?
            .bearer_auth(token)
            .multipart(form),
        )
        .await
    }

    /// Edits a webhook-owned message with the scoped bearer credential.
    /// # Errors
    /// Returns transport, backend or decoding failures.
    pub async fn edit_webhook_message(
        &self,
        webhook: Uuid,
        message: Uuid,
        token: &str,
        request: &UpdateMessageRequest,
    ) -> Result<Message, Error> {
        self.anonymous_json(
            self.anonymous_route_request(
                &routes::PUT_WEBHOOKS_WEBHOOK_ID_MESSAGES_MESSAGE_ID,
                &[webhook.to_string(), message.to_string()],
            )?
            .bearer_auth(token)
            .json(request),
        )
        .await
    }

    /// Deletes a webhook-owned message with the scoped bearer credential.
    /// # Errors
    /// Returns transport or backend rejection.
    pub async fn delete_webhook_message(
        &self,
        webhook: Uuid,
        message: Uuid,
        token: &str,
    ) -> Result<(), Error> {
        self.anonymous_response(
            self.anonymous_route_request(
                &routes::DELETE_WEBHOOKS_WEBHOOK_ID_MESSAGES_MESSAGE_ID,
                &[webhook.to_string(), message.to_string()],
            )?
            .bearer_auth(token),
        )
        .await
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    //! Tests webhook creation response decoding without exercising transport.

    use super::CreatedWebhook;

    #[test]
    fn creation_response_requires_one_time_token() {
        assert!(serde_json::from_str::<CreatedWebhook>(r#"{"id":"id","name":"name"}"#).is_err());
    }
}
