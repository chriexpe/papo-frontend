//! Real scoped webhook identity/embeds and backend image-format authorization.

use super::{PNG, Result, id, is_problem};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use papo_api::wire::{
    CreateEmojiRequest, CreateWebhookRequest, EmbedInput, EmbedMediaInput, ExternalAuthor, Message,
    UpdateWebhookIdentityRequest,
};
use papo_sdk::{
    AttachmentEdit, MediaSource, OutgoingAttachment, OutgoingMessage, Session, Uuid,
    operations::webhooks::WebhookMessage,
};

pub async fn prove(owner: &Session, member: &Session, channel: Uuid) -> Result {
    let operations = owner.operations();
    let created = operations
        .create_webhook(CreateWebhookRequest {
            name: "sdk-proof-hook".into(),
            channel_id: channel.to_string(),
        })
        .await?
        .value;
    let webhook = id(created.webhook.id.as_deref())?;
    let message = prove_streamed_message(owner, webhook, created.token.clone()).await?;
    operations
        .update_webhook(
            webhook,
            UpdateWebhookIdentityRequest {
                display_name: Some("synthetic identity".into()),
                ..Default::default()
            },
        )
        .await?;
    let edited = operations
        .edit_webhook_message(
            webhook,
            message,
            created.token.clone(),
            "synthetic edited foreign".into(),
            None,
        )
        .await?
        .value;
    assert_eq!(
        edited
            .external_author
            .as_ref()
            .and_then(|author| author.id.as_deref()),
        Some("synthetic-foreign-id")
    );
    super::interactions::prove(owner, member, channel, message).await?;
    prove_revoke_and_denial(owner, member, channel, webhook, message, created.token).await?;
    prove_emoji(owner, member).await
}

// Preparation remains in the existing account staging owner; the proof sends no inline bytes.
async fn webhook_input(owner: &Session) -> Result<WebhookMessage> {
    let outgoing = owner.outgoing();
    let staged = outgoing
        .stage_attachment(std::io::Cursor::new(BASE64.decode(PNG)?))
        .await?;
    let pending =
        outgoing.begin_staging(std::io::Cursor::new(b"synthetic spoiler file".to_vec()))?;
    Ok(WebhookMessage {
        message: OutgoingMessage {
            content: "synthetic foreign message".into(),
            embeds: vec![EmbedInput {
                title: Some("synthetic confirmed embed".into()),
                image: Some(EmbedMediaInput {
                    attachment_name: Some("original.png".into()),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            attachments: vec![
                OutgoingAttachment::from_staged("original.png", staged).with_edit(AttachmentEdit {
                    random_name: true,
                    ..Default::default()
                }),
                OutgoingAttachment::from_pending("spoiler.txt", pending).with_spoiler(true),
            ],
            ..Default::default()
        },
        external_author: Some(ExternalAuthor {
            source: Some("synthetic-provider".into()),
            id: Some("synthetic-foreign-id".into()),
            name: Some("synthetic foreign author".into()),
            ..Default::default()
        }),
        external_message_id: Some("sdk-proof-external-id".into()),
    })
}

// Scoped upload dispatch and its returned identity/metadata are one independently checked contract.
async fn prove_streamed_message(owner: &Session, webhook: Uuid, token: String) -> Result<Uuid> {
    let outgoing = owner.outgoing();
    let before = outgoing.subscribe().await?.borrow().operations.len();
    let foreign = owner
        .operations()
        .execute_webhook(webhook, token, webhook_input(owner).await?)
        .await?
        .value;
    assert_eq!(
        foreign.webhook_id.as_deref(),
        Some(webhook.to_string().as_str())
    );
    let author = foreign.external_author.as_ref().ok_or("foreign identity")?;
    assert_eq!(author.id.as_deref(), Some("synthetic-foreign-id"));
    prove_embed_image(owner, &foreign).await?;
    let attachments = foreign
        .attachments
        .as_ref()
        .ok_or("uploaded attachment metadata")?;
    assert_eq!(
        attachments.len(),
        1,
        "embed-only media is not duplicated in the tray"
    );
    assert!(attachments.iter().any(|attachment| {
        attachment.original_file_name.as_deref() == Some("spoiler.txt")
            && attachment.spoiler == Some(true)
    }));
    assert!(
        attachments
            .iter()
            .all(|attachment| attachment.original_file_name.as_deref() != Some("original.png"))
    );
    assert_eq!(
        outgoing.subscribe().await?.borrow().operations.len(),
        before,
        "scoped uploads do not create ordinary outgoing operations"
    );
    id(foreign.id.as_deref())
}

async fn prove_embed_image(owner: &Session, message: &Message) -> Result {
    let embed = message
        .embeds
        .as_ref()
        .and_then(|embeds| {
            embeds
                .iter()
                .find(|embed| embed.title.as_deref() == Some("synthetic confirmed embed"))
        })
        .ok_or("authored embed was not returned")?;
    let image = embed
        .image
        .as_ref()
        .ok_or("authored embed image was not stored")?;
    let expected = BASE64.decode(PNG)?;
    assert_eq!(embed.source_type.as_deref(), Some("custom"));
    assert_eq!(image.mime_type.as_deref(), Some("image/png"));
    assert_eq!(image.size_bytes, Some(i64::try_from(expected.len())?));
    // Upload dimensions are optional backend evidence. Preserve unknown dimensions instead
    // of requiring the server to probe a raster merely because its MIME is an image.
    if let Some(width) = image.width {
        assert_eq!(width, 1);
    }
    if let Some(height) = image.height {
        assert_eq!(height, 1);
    }
    // The pinned backend keeps attachment-backed MediaSHA private and returns no image URL.
    // Its authorized embed endpoint relays the original blob, including image-only embeds.
    assert!(image.url.is_none());
    let picture = owner
        .media()
        .fetch(MediaSource::EmbedImage {
            embed: id(embed.id.as_deref())?,
            revision: embed
                .fetched_at
                .as_ref()
                .or(embed.created_at.as_ref())
                .ok_or("authored embed revision was not returned")?
                .clone(),
        })
        .await?
        .value;
    assert_eq!(picture.content_type.as_deref(), Some("image/png"));
    assert_eq!(
        picture.bytes.as_ref(),
        expected.as_slice(),
        "the renamed staged image resolves to its exact original bytes through the SDK relay"
    );
    Ok(())
}

async fn prove_revoke_and_denial(
    owner: &Session,
    member: &Session,
    channel: Uuid,
    webhook: Uuid,
    message: Uuid,
    token: String,
) -> Result {
    let operations = owner.operations();
    assert!(is_problem(
        &member
            .operations()
            .create_webhook(CreateWebhookRequest {
                name: "denied".into(),
                channel_id: channel.to_string(),
            })
            .await,
        403,
        &papo_api::ProblemKind::Forbidden,
    ));
    operations
        .delete_webhook_message(webhook, message, token.clone())
        .await?;
    operations.delete_webhook(webhook).await?;
    assert!(is_problem(
        &operations
            .execute_webhook(
                webhook,
                token,
                WebhookMessage {
                    message: OutgoingMessage {
                        content: "revoked".into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .await,
        401,
        &papo_api::ProblemKind::Unauthorized,
    ));
    Ok(())
}

async fn prove_emoji(owner: &Session, member: &Session) -> Result {
    // A complete synthetic 1x1 PNG; no external media, credentials or client decoders.
    let request = CreateEmojiRequest {
        name: "sdk_proof_static".into(),
        format: "PNG".into(),
        image_blob: PNG.into(),
    };
    assert!(is_problem(
        &member.operations().create_emoji(request.clone()).await,
        403,
        &papo_api::ProblemKind::Forbidden,
    ));
    let emoji = owner.operations().create_emoji(request).await?.value;
    owner
        .operations()
        .delete_emoji(id(emoji.id.as_deref())?)
        .await?;
    Ok(())
}
