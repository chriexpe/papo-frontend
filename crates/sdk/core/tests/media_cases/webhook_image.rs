//! A webhook's image: the backend announces no change to it, so the session that changes it lets
//! the held one go, and the next fetch reads what the server serves now.

use super::*;
use papo_sdk::operations::webhooks::UpdateWebhookIdentityRequest;

fn image_answer(webhook: Uuid, bytes: &[u8], status: u16) -> EncodedMedia {
    let mut answer = encoded(format!("/webhooks/{webhook}/avatar"), BTreeSet::new());
    answer.bytes = bytes.to_vec();
    answer.status = status;
    answer
}

fn new_image() -> UpdateWebhookIdentityRequest {
    UpdateWebhookIdentityRequest {
        display_name: None,
        avatar: Some("bmV3".into()),
        avatar_format: Some("PNG".into()),
    }
}

#[test]
fn a_webhook_image_this_session_changes_is_read_again() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let webhook = Uuid::from_u128(0xB00);
        let source = MediaSource::WebhookAvatar { webhook };
        f.server()
            .set_encoded_media(image_answer(webhook, b"old", 200))
            .await?;
        assert_eq!(
            &*session.media().fetch(source.clone()).await?.value.bytes,
            b"old"
        );
        f.server()
            .set_encoded_media(image_answer(webhook, b"new", 200))
            .await?;
        assert_eq!(
            &*session.media().fetch(source.clone()).await?.value.bytes,
            b"old",
            "held until something says it changed"
        );
        session
            .operations()
            .update_webhook(webhook, new_image())
            .await?;
        assert_eq!(&*session.media().fetch(source).await?.value.bytes, b"new");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_webhook_image_taken_away_is_gone_for_the_next_fetch() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let webhook = Uuid::from_u128(0xB01);
        let source = MediaSource::WebhookAvatar { webhook };
        f.server()
            .set_encoded_media(image_answer(webhook, b"old", 200))
            .await?;
        session.media().fetch(source.clone()).await?;
        f.server()
            .set_encoded_media(image_answer(webhook, b"", 404))
            .await?;
        let removal = UpdateWebhookIdentityRequest {
            display_name: None,
            avatar: Some(String::new()),
            avatar_format: Some(String::new()),
        };
        session
            .operations()
            .update_webhook(webhook, removal)
            .await?;
        assert!(session.media().fetch(source).await.is_err());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_display_name_change_keeps_the_held_image() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let webhook = Uuid::from_u128(0xB02);
        let source = MediaSource::WebhookAvatar { webhook };
        f.server()
            .set_encoded_media(image_answer(webhook, b"old", 200))
            .await?;
        session.media().fetch(source.clone()).await?;
        f.server()
            .set_encoded_media(image_answer(webhook, b"new", 200))
            .await?;
        let rename = UpdateWebhookIdentityRequest {
            display_name: Some("Deploys".into()),
            avatar: None,
            avatar_format: None,
        };
        session.operations().update_webhook(webhook, rename).await?;
        assert_eq!(&*session.media().fetch(source).await?.value.bytes, b"old");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
