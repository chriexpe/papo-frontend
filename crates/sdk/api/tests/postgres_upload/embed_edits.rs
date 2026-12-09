//! Pinned backend omission-versus-empty custom replacement, including private image identity.

use papo_api::{
    RestClient,
    wire::{Message, UpdateMessageRequest},
};

pub(super) async fn verify(client: &RestClient, original: &Message) {
    let id = original.id.as_deref().unwrap().parse().unwrap();
    let original_embed = original.embeds.as_ref().unwrap().first().unwrap();
    assert!(original_embed.image.is_some());
    assert!(original_embed.image.as_ref().unwrap().url.is_none());

    let retained = client
        .update_message(
            id,
            &UpdateMessageRequest {
                content: "text-only edit retains private embed media".into(),
                embeds: None,
            },
        )
        .await
        .unwrap();
    let retained_embed = retained.embeds.as_ref().unwrap().first().unwrap();
    assert_eq!(retained_embed.id, original_embed.id);
    assert_eq!(
        serde_json::to_value(&retained_embed.image).unwrap(),
        serde_json::to_value(&original_embed.image).unwrap(),
    );
    let fetched = client
        .embed(retained_embed.id.as_deref().unwrap().parse().unwrap())
        .await
        .unwrap();
    assert!(fetched.image_data.is_some_and(|image| !image.is_empty()));

    let cleared = client
        .update_message(
            id,
            &UpdateMessageRequest {
                content: "explicit replacement clears custom embeds".into(),
                embeds: Some(Vec::new()),
            },
        )
        .await
        .unwrap();
    assert!(cleared.embeds.as_ref().is_none_or(|embeds| {
        embeds
            .iter()
            .all(|embed| embed.source_type.as_deref() != Some("custom"))
    }));
}
