//! Owned GIF durability through the real media, expression, draft and outgoing owners.

#![cfg(feature = "test-support")]

#[path = "owned_gif_cases/admission.rs"]
mod admission;
mod fixture;
#[path = "owned_gif_cases/handoff.rs"]
mod handoff;
#[path = "owned_gif_cases/retention.rs"]
mod retention;
#[path = "owned_gif_cases/saved_source.rs"]
mod saved_source;

use base64::Engine;
use fixture::{Fixture, Result, login, register};
use papo_sdk::{
    DraftBody, MediaSource, OperationKind, OperationState, OutgoingAttachment, OutgoingMessage,
    OwnedGif, OwnedGifSource, Session, UnixMicros, Uuid,
};
use papo_test_server::{Config, EncodedMedia};
use std::{collections::BTreeSet, sync::Arc};

fn id(value: u128) -> Uuid {
    Uuid::from_u128(0xc000_0000_0000_4000_8000_0000_0000_0000 + value)
}

fn gif(tint: u8) -> Vec<u8> {
    vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, tint, 0, 0, 255, 255, 255,
        0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 0x01, 0, 0x3b,
    ]
}

async fn accounts(f: &Fixture) -> Result<(Session, Session, Uuid)> {
    let client = f.client().handle();
    let server = client
        .add_server(&f.server().base_url(), UnixMicros(0))
        .await?
        .id;
    let auth = client.auth(server)?;
    register(&auth, "gifowner").await?;
    register(&auth, "gifother").await?;
    let channel = f
        .server()
        .create_channel("owned gifs")
        .await?
        .id
        .unwrap()
        .parse()?;
    let first = login(&auth, "gifowner").await?;
    let other = login(&auth, "gifother").await?;
    fixture::online(&first).await?;
    fixture::online(&other).await?;
    Ok((first, other, channel))
}

fn path(source: &OwnedGifSource) -> String {
    match source {
        OwnedGifSource::Attachment(id) => format!("/attachments/{id}"),
        OwnedGifSource::EmbedImage { embed, .. } => format!("/embeds/{embed}"),
    }
}

async fn source(
    f: &Fixture,
    sessions: &[&Session],
    value: u8,
    relay: bool,
) -> Result<OwnedGifSource> {
    let source = if relay {
        OwnedGifSource::EmbedImage {
            embed: id(1_000 + u128::from(value)),
            revision: "fixture-revision".into(),
        }
    } else {
        OwnedGifSource::Attachment(id(u128::from(value)))
    };
    let bytes = if let OwnedGifSource::EmbedImage { embed, .. } = &source {
        serde_json::to_vec(&serde_json::json!({
            "id": embed.to_string(), "source_type": "link", "fetch_method": "gif",
            "image": {"mime_type": "image/gif", "width": 1, "height": 1},
            "image_data": base64::engine::general_purpose::STANDARD.encode(gif(value)),
        }))?
    } else {
        gif(value)
    };
    f.server()
        .set_encoded_media(EncodedMedia {
            path: path(&source),
            bytes,
            users: sessions
                .iter()
                .map(|session| session.account().user().to_string())
                .collect(),
            etag: None,
            status: 200,
            content_range: None,
            ranges: !relay,
        })
        .await?;
    Ok(source)
}

async fn deny(f: &Fixture, source: &OwnedGifSource) -> Result {
    f.server()
        .set_encoded_media(EncodedMedia {
            path: path(source),
            bytes: Vec::new(),
            users: BTreeSet::new(),
            etag: None,
            status: 404,
            content_range: None,
            ranges: false,
        })
        .await?;
    Ok(())
}

async fn acquire(f: &Fixture, session: &Session, value: u8, relay: bool) -> Result<OwnedGif> {
    let source = source(f, &[session], value, relay).await?;
    Ok(session
        .expressions()
        .acquire_owned_gif(source, format!("fixture-{value}.gif"))
        .await?)
}

async fn read(session: &Session, owned: &OwnedGif) -> Result<Vec<u8>> {
    Ok(session
        .media()
        .fetch(MediaSource::OwnedGif(owned.id))
        .await?
        .value
        .bytes
        .to_vec())
}

fn message(attachment: OutgoingAttachment) -> OutgoingMessage {
    OutgoingMessage {
        attachments: vec![attachment],
        ..Default::default()
    }
}

fn body(attachment: OutgoingAttachment) -> DraftBody {
    DraftBody {
        message: message(attachment),
        mentions: Vec::new(),
    }
}

async fn state(
    session: &Session,
    local: Uuid,
    wanted: OperationState,
) -> Result<Arc<papo_sdk::Operation>> {
    let mut subscription = session.outgoing().subscribe().await?;
    loop {
        if let Some(operation) = subscription
            .borrow_and_update()
            .operations
            .iter()
            .find(|operation| operation.id == local && operation.state == wanted)
            .cloned()
        {
            return Ok(operation);
        }
        subscription.changed().await?;
    }
}
