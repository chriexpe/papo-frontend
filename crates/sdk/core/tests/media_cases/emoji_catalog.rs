//! The custom emoji catalog over loopback: every page listed, kept across a relaunch, images in
//! the media store, a missing image listed again, a failed listing keeping what it had.

use super::{accounts, encoded};
use crate::fixture::{self, Fixture, Result};
use papo_sdk::{EmojiCatalog, EmojiCatalogUpdate, MediaSource, Session, Uuid};
use papo_test_server::{Config, ServerEmoji};
use std::{collections::BTreeSet, sync::Arc, time::Duration};
use tokio::sync::watch;

fn roster(count: u128) -> Vec<ServerEmoji> {
    (0..count)
        .map(|index| ServerEmoji {
            id: Uuid::from_u128(0xE000 + index).to_string(),
            name: format!("emoji_{index}"),
            format: "png".into(),
            created_at: format!("2026-01-01T00:00:{:02}Z", index % 60),
            image: image(index),
        })
        .collect()
}

fn image(index: u128) -> Vec<u8> {
    format!("image {index}").into_bytes()
}

/// The next catalog the watch publishes that `ready` accepts.
async fn catalog_where(
    updates: &mut watch::Receiver<EmojiCatalogUpdate>,
    ready: impl Fn(&EmojiCatalog) -> bool,
) -> Result<Arc<EmojiCatalog>> {
    let wait = async {
        loop {
            if let EmojiCatalogUpdate::Ready(catalog) = &*updates.borrow_and_update()
                && ready(catalog)
            {
                return Ok(Arc::clone(catalog));
            }
            updates.changed().await?;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait).await?
}

async fn signed_in(f: &Fixture) -> Result<Session> {
    Ok(accounts(f).await?.0)
}

#[test]
fn every_page_is_listed_on_connect_with_its_images_in_the_store() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        f.server().set_emojis(roster(30)).await;
        let session = signed_in(&f).await?;
        let mut updates = session.emoji_catalog().subscribe().await?;
        let catalog = catalog_where(&mut updates, |catalog| catalog.emojis.len() == 30).await?;
        let names: Vec<_> = catalog
            .emojis
            .iter()
            .map(|emoji| emoji.name.as_str())
            .collect();
        assert_eq!(names.first(), Some(&"emoji_0"));
        assert_eq!(
            names.last(),
            Some(&"emoji_29"),
            "the second page follows the first"
        );
        let last = &catalog.emojis[29];
        let cached = session.media().cached(last.source()).await?;
        assert_eq!(&*cached.value.bytes, image(29).as_slice());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_relaunch_reads_the_kept_catalog_before_listing_again() -> Result {
    let mut f = Fixture::new(Config::default())?;
    let account = f.run(async {
        f.server().set_emojis(roster(3)).await;
        let session = signed_in(&f).await?;
        let mut updates = session.emoji_catalog().subscribe().await?;
        catalog_where(&mut updates, |catalog| catalog.emojis.len() == 3).await?;
        Ok::<_, Box<dyn std::error::Error>>(session.account())
    })??;
    f.reopen()?;
    f.run(async {
        // The server's emoji are gone; the kept catalog still answers first.
        f.server().set_emojis(Vec::new()).await;
        let session = f.client().handle().session(account)?;
        let mut updates = session.emoji_catalog().subscribe().await?;
        let kept = catalog_where(&mut updates, |_| true).await?;
        assert_eq!(kept.emojis.len(), 3);
        fixture::online(&session).await?;
        let listed = catalog_where(&mut updates, |catalog| catalog.emojis.is_empty()).await?;
        assert_ne!(
            listed.revision, kept.revision,
            "a change has a new revision"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_missing_image_lists_again_and_then_draws() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        f.server().set_emojis(roster(2)).await;
        let session = signed_in(&f).await?;
        let mut updates = session.emoji_catalog().subscribe().await?;
        let catalog = catalog_where(&mut updates, |catalog| catalog.emojis.len() == 2).await?;
        session.media().clear_cache().await?;
        let source = catalog.emojis[1].source();
        assert!(session.media().cached(source.clone()).await.is_err());
        let fetched = session.media().fetch(source).await?;
        assert_eq!(&*fetched.value.bytes, image(1).as_slice());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_missing_image_lists_at_most_once_in_the_interval_and_an_unknown_one_never() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        f.server().set_emojis(roster(1)).await;
        let session = signed_in(&f).await?;
        let mut updates = session.emoji_catalog().subscribe().await?;
        let catalog = catalog_where(&mut updates, |catalog| catalog.emojis.len() == 1).await?;
        let known = catalog.emojis[0].source();
        let pages = f.server().emoji_pages_served().await;
        // The catalog doesn't name it: nothing to list.
        let gone = MediaSource::Emoji {
            id: Uuid::from_u128(0xDEAD),
            revision: "2026-01-01T00:00:00Z".into(),
        };
        assert!(session.media().fetch(gone).await.is_err());
        assert_eq!(f.server().emoji_pages_served().await, pages);
        session.media().clear_cache().await?;
        assert!(session.media().fetch(known.clone()).await.is_ok());
        assert_eq!(
            f.server().emoji_pages_served().await,
            pages + 1,
            "one listing"
        );
        // Within the interval a second miss doesn't list again.
        session.media().clear_cache().await?;
        assert!(session.media().fetch(known).await.is_err());
        assert_eq!(f.server().emoji_pages_served().await, pages + 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_failed_listing_keeps_the_catalog_it_had() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        f.server().set_emojis(roster(2)).await;
        let session = signed_in(&f).await?;
        let mut updates = session.emoji_catalog().subscribe().await?;
        let before = catalog_where(&mut updates, |catalog| catalog.emojis.len() == 2).await?;
        // The connection's own listing may still be finishing: a refresh now would take its
        // answer. One refresh settles it, so the next one lists for itself.
        session.emoji_catalog().refresh().await?;
        let mut failing = encoded("/emojis".into(), BTreeSet::new());
        failing.status = 500;
        f.server().set_encoded_media(failing).await?;
        assert!(session.emoji_catalog().refresh().await.is_err());
        let after = catalog_where(&mut updates, |_| true).await?;
        assert_eq!(after, before);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_new_connection_lists_again_and_removing_the_account_closes_the_catalog() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        f.server().set_emojis(roster(1)).await;
        let session = signed_in(&f).await?;
        let mut updates = session.emoji_catalog().subscribe().await?;
        catalog_where(&mut updates, |catalog| catalog.emojis.len() == 1).await?;
        // Added elsewhere: no event says so, the next connection lists it.
        f.server().set_emojis(roster(2)).await;
        let before = fixture::online(&session).await?;
        session.reconnect()?;
        let mut status = session.subscribe_connection();
        fixture::wait_for(&mut status, |status| {
            status.state == papo_sdk::ConnectionState::Online && status.generation > before
        })
        .await?;
        catalog_where(&mut updates, |catalog| catalog.emojis.len() == 2).await?;
        f.client()
            .handle()
            .remove_account(session.account())
            .await?;
        let closed = async {
            loop {
                if matches!(*updates.borrow_and_update(), EmojiCatalogUpdate::Closed) {
                    return Ok::<_, Box<dyn std::error::Error>>(());
                }
                updates.changed().await?;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), closed).await??;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_emoji_this_session_creates_or_deletes_is_in_the_catalog_when_the_call_returns() -> Result {
    use base64::Engine;
    use papo_sdk::operations::emojis::CreateEmojiRequest;

    let f = Fixture::new(Config::default())?;
    f.run(async {
        f.server().set_emojis(roster(2)).await;
        let session = signed_in(&f).await?;
        let mut updates = session.emoji_catalog().subscribe().await?;
        catalog_where(&mut updates, |catalog| catalog.emojis.len() == 2).await?;
        // The connection's own listing may still be finishing: settle it first.
        session.emoji_catalog().refresh().await?;
        let pages = f.server().emoji_pages_served().await;
        let names = |updates: &mut watch::Receiver<EmojiCatalogUpdate>| -> Vec<String> {
            match &*updates.borrow_and_update() {
                EmojiCatalogUpdate::Ready(catalog) => catalog
                    .emojis
                    .iter()
                    .map(|emoji| emoji.name.clone())
                    .collect(),
                _ => Vec::new(),
            }
        };
        let request = CreateEmojiRequest {
            name: "party".into(),
            image_blob: base64::engine::general_purpose::STANDARD.encode(image(9)),
            format: "png".into(),
        };
        let created = session.operations().create_emoji(request).await?;
        let id: Uuid = created.value.id.clone().unwrap_or_default().parse()?;
        // No waiting: the answer joined the catalog before the call returned, image and all.
        assert!(names(&mut updates).contains(&"party".to_owned()));
        let party = match &*updates.borrow() {
            EmojiCatalogUpdate::Ready(catalog) => catalog.get(id).expect("in the catalog").source(),
            _ => panic!("the catalog is ready"),
        };
        let cached = session.media().cached(party).await?;
        assert_eq!(&*cached.value.bytes, image(9).as_slice());
        session.operations().delete_emoji(id).await?;
        let after = names(&mut updates);
        assert!(!after.contains(&"party".to_owned()));
        assert_eq!(after.len(), 2);
        // Someone else deleted one already: the 404 still takes it out.
        f.server().set_emojis(roster(1)).await;
        let gone = Uuid::from_u128(0xE001);
        assert!(session.operations().delete_emoji(gone).await.is_err());
        assert_eq!(names(&mut updates), ["emoji_0"]);
        assert_eq!(
            f.server().emoji_pages_served().await,
            pages,
            "no listing: the changes patched the catalog"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn another_clients_emoji_is_listed_on_its_event_and_this_sessions_own_is_not_listed_again() -> Result
{
    use base64::Engine;
    use papo_api::gateway::{EmojiCreatedEvent, EmojiSummary, KnownEvent};
    use papo_sdk::operations::emojis::CreateEmojiRequest;

    let f = Fixture::new(Config::default())?;
    f.run(async {
        f.server().set_emojis(roster(2)).await;
        let session = signed_in(&f).await?;
        let mut updates = session.emoji_catalog().subscribe().await?;
        catalog_where(&mut updates, |catalog| catalog.emojis.len() == 2).await?;
        session.emoji_catalog().refresh().await?;
        let pages = f.server().emoji_pages_served().await;
        // This session's own: the server announces it too, and the answer already patched it.
        let request = CreateEmojiRequest {
            name: "party".into(),
            image_blob: base64::engine::general_purpose::STANDARD.encode(image(9)),
            format: "png".into(),
        };
        let party = session.operations().create_emoji(request).await?.value;
        // Another client's, whose event comes after this session's own.
        let mut on_server = roster(3);
        let theirs = on_server[2].clone();
        on_server.insert(
            2,
            ServerEmoji {
                id: party.id.clone().unwrap_or_default(),
                name: "party".into(),
                format: "png".into(),
                created_at: party.created_at.clone().unwrap_or_default(),
                image: image(9),
            },
        );
        f.server().set_emojis(on_server).await;
        let event = EmojiCreatedEvent {
            emoji: EmojiSummary {
                id: theirs.id.clone(),
                name: theirs.name.clone(),
                format: theirs.format.clone(),
                created_by: None,
                created_at: theirs.created_at.clone(),
            },
        };
        f.server()
            .emit_event(KnownEvent::EmojiCreated(Box::new(event)))
            .await?;
        let id: Uuid = theirs.id.parse()?;
        let catalog = catalog_where(&mut updates, |catalog| catalog.get(id).is_some()).await?;
        assert_eq!(catalog.emojis.len(), 4);
        let cached = session
            .media()
            .cached(catalog.get(id).unwrap().source())
            .await?;
        assert_eq!(
            &*cached.value.bytes,
            image(2).as_slice(),
            "its image came with the list"
        );
        assert_eq!(
            f.server().emoji_pages_served().await,
            pages + 1,
            "one listing, for the other client's: none for this session's own"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
