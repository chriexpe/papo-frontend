//! Avatars: one key per person, fetched publicly and unconditionally, kept fresh by the SDK once
//! per launch, taken from the profile reads that carry them, and let go when the server says
//! they are gone or changed. Consumers learn of every change through `MediaService::changes`.

use super::*;
use base64::Engine;
use papo_api::wire::UserProfile;
use papo_sdk::AccountId;
use std::time::Duration;

fn avatar_answer(user: Uuid, bytes: &[u8], status: u16) -> EncodedMedia {
    let mut answer = encoded(format!("/users/{user}/avatar"), BTreeSet::new());
    answer.bytes = bytes.to_vec();
    answer.status = status;
    answer
}

fn profile(user: Uuid, username: &str, avatar: Option<&[u8]>) -> UserProfile {
    UserProfile {
        id: Some(user.to_string()),
        username: Some(username.into()),
        avatar_blob: avatar.map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes)),
        avatar_format: Some(if avatar.is_some() { "png" } else { "" }.into()),
        ..UserProfile::default()
    }
}

/// Sets `profile` on the server and waits until `session` has applied the avatar change event
/// it sends (events are published after their commit).
async fn change_profile(f: &Fixture, session: &Session, profile: UserProfile) -> Result {
    let mut events = session.subscribe_events();
    f.server().set_profile(profile).await?;
    while events.next().await?.value.kind() != "avatar_update" {}
    Ok(())
}

/// A first launch that downloads `user`'s avatar as `first` sees it, then a relaunch with the
/// server answering `answer`: the relaunched session, signed in again from the kept credential.
fn relaunch(
    mut f: Fixture,
    answer: impl FnOnce(Uuid) -> EncodedMedia,
) -> Result<(Fixture, Session, Uuid)> {
    let (account, user): (AccountId, Uuid) = f.run(async {
        let (session, other) = accounts(&f).await?;
        let user = other.account().user();
        f.server()
            .set_encoded_media(avatar_answer(user, b"first", 200))
            .await?;
        session
            .media()
            .fetch(MediaSource::UserAvatar { user })
            .await?;
        f.server().set_encoded_media(answer(user)).await?;
        Ok::<_, Box<dyn std::error::Error>>((session.account(), user))
    })??;
    f.reopen()?;
    let session = f.run(async {
        let session = f.client().handle().session(account)?;
        fixture::online(&session).await?;
        f.server().take_media_observations().await;
        Ok::<_, Box<dyn std::error::Error>>(session)
    })??;
    Ok((f, session, user))
}

#[test]
fn an_avatar_is_fetched_without_credentials_or_conditions_then_read_from_disk() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, other) = accounts(&f).await?;
        let user = other.account().user();
        f.server()
            .set_encoded_media(avatar_answer(user, b"first", 200))
            .await?;
        f.server().take_media_observations().await;
        let avatar = MediaSource::UserAvatar { user };
        assert_eq!(
            &*session.media().fetch(avatar.clone()).await?.value.bytes,
            b"first"
        );
        assert_eq!(&*session.media().fetch(avatar).await?.value.bytes, b"first");
        let observations = f.server().take_media_observations().await;
        assert_eq!(observations.len(), 1, "fetched once this launch");
        assert!(
            observations
                .iter()
                .all(|request| !request.cookie && !request.authorization && !request.conditional)
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_launch_shows_the_held_avatar_then_adopts_the_new_one() -> Result {
    let f = Fixture::new(Config::default())?;
    let (f, session, user) = relaunch(f, |user| avatar_answer(user, b"second", 200))?;
    f.run(async {
        let media = session.media();
        let mut changes = media.changes();
        changes.borrow_and_update();
        let avatar = MediaSource::UserAvatar { user };
        assert_eq!(&*media.fetch(avatar.clone()).await?.value.bytes, b"first");
        changes.changed().await?;
        assert_eq!(&*media.cached(avatar.clone()).await?.value.bytes, b"second");
        assert_eq!(&*media.fetch(avatar).await?.value.bytes, b"second");
        assert_eq!(
            f.server().take_media_observations().await.len(),
            1,
            "refetched once this launch"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_failed_refetch_keeps_the_held_avatar_and_the_next_connection_tries_again() -> Result {
    for status in [401, 500] {
        assert_refetch_keeps_avatar(status)?;
    }
    Ok(())
}

fn assert_refetch_keeps_avatar(status: u16) -> Result {
    let f = Fixture::new(Config::default())?;
    let (f, session, user) = relaunch(f, |user| avatar_answer(user, b"", status))?;
    f.run(async {
        let media = session.media();
        let avatar = MediaSource::UserAvatar { user };
        let mut asked = 0;
        while asked == 0 {
            assert_eq!(&*media.cached(avatar.clone()).await?.value.bytes, b"first");
            asked += f.server().take_media_observations().await.len();
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        for _ in 0..5 {
            assert_eq!(&*media.cached(avatar.clone()).await?.value.bytes, b"first");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            f.server().take_media_observations().await.is_empty(),
            "reads on the same connection don't ask again"
        );
        session.reconnect()?;
        while f.server().take_media_observations().await.is_empty() {
            assert_eq!(&*media.cached(avatar.clone()).await?.value.bytes, b"first");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_avatar_the_server_removed_is_let_go_and_announced() -> Result {
    let f = Fixture::new(Config::default())?;
    let (f, session, user) = relaunch(f, |user| avatar_answer(user, b"", 404))?;
    f.run(async {
        let media = session.media();
        let mut changes = media.changes();
        changes.borrow_and_update();
        let avatar = MediaSource::UserAvatar { user };
        assert_eq!(&*media.fetch(avatar.clone()).await?.value.bytes, b"first");
        changes.changed().await?;
        assert!(matches!(
            media.cached(avatar).await,
            Err(MediaError::Unavailable)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_profile_read_stores_the_avatar_it_carries() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, other) = accounts(&f).await?;
        let user = other.account().user();
        change_profile(&f, &session, profile(user, "media-second", Some(b"inline"))).await?;
        session.profiles(&[user]).await?;
        f.server().take_media_observations().await;
        let avatar = MediaSource::UserAvatar { user };
        assert_eq!(
            &*session.media().fetch(avatar).await?.value.bytes,
            b"inline"
        );
        assert!(
            f.server().take_media_observations().await.is_empty(),
            "no download: the profile read was this launch's fetch"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

/// The server changes `user`'s profile while this session is not connected, so no event tells it.
async fn change_while_away(f: &Fixture, session: &Session, profile: UserProfile) -> Result {
    f.server().set_gateway_accepting(false).await;
    f.server().disconnect_gateways();
    f.server().set_profile(profile).await?;
    f.server().set_gateway_accepting(true).await;
    let generation = session.generation();
    session.reconnect()?;
    // Past the complete refresh of the new connection, which is what keeps the profile.
    let mut resources = session.subscribe_resources();
    resources
        .wait_for(|snapshot| snapshot.generation != generation && snapshot.channel_census_complete)
        .await?;
    fixture::online(session).await?;
    Ok(())
}

#[test]
fn a_reconnect_applies_the_new_or_removed_avatar_of_a_profile_it_kept() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, other) = accounts(&f).await?;
        let user = other.account().user();
        let avatar = MediaSource::UserAvatar { user };
        change_profile(&f, &session, profile(user, "media-second", Some(b"first"))).await?;
        session.profiles(&[user]).await?;
        assert_eq!(
            &*session.media().fetch(avatar.clone()).await?.value.bytes,
            b"first"
        );

        // Replaced while away: the refresh that keeps the profile also keeps its new picture.
        change_while_away(&f, &session, profile(user, "media-second", Some(b"second"))).await?;
        assert!(
            session
                .subscribe_resources()
                .borrow()
                .profiles
                .get(user)
                .is_some()
        );
        assert_eq!(
            &*session.media().fetch(avatar.clone()).await?.value.bytes,
            b"second"
        );

        // Removed while away: the held picture is let go.
        change_while_away(&f, &session, profile(user, "media-second", None)).await?;
        assert!(
            session
                .subscribe_resources()
                .borrow()
                .profiles
                .get(user)
                .is_some()
        );
        assert!(matches!(
            session.media().cached(avatar).await,
            Err(MediaError::Unavailable)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_avatar_change_is_announced_and_the_next_read_fetches_it() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, other) = accounts(&f).await?;
        let user = other.account().user();
        let avatar = MediaSource::UserAvatar { user };
        f.server()
            .set_encoded_media(avatar_answer(user, b"first", 200))
            .await?;
        session.media().fetch(avatar.clone()).await?;
        let mut changes = session.media().changes();
        changes.borrow_and_update();
        f.server()
            .set_encoded_media(avatar_answer(user, b"second", 200))
            .await?;
        // The pinned backend's avatar_update event: the held avatar is let go.
        change_profile(&f, &session, profile(user, "media-second", Some(b"second"))).await?;
        changes.changed().await?;
        assert_eq!(
            &*session.media().fetch(avatar).await?.value.bytes,
            b"second"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn an_avatar_download_a_change_overtook_stores_nothing() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, other) = accounts(&f).await?;
        let user = other.account().user();
        let avatar = MediaSource::UserAvatar { user };
        f.server()
            .set_encoded_media(avatar_answer(user, b"old", 200))
            .await?;
        let mut hold = f
            .server()
            .hold_next_rest("GET", &format!("/users/{user}/avatar"))
            .await?;
        let media = session.media();
        let request = avatar.clone();
        let pending = tokio::spawn(async move { media.fetch(request).await });
        hold.wait_started().await?;
        f.server()
            .set_encoded_media(avatar_answer(user, b"new", 200))
            .await?;
        change_profile(&f, &session, profile(user, "media-second", Some(b"new"))).await?;
        assert_eq!(
            &*pending.await??.value.bytes,
            b"new",
            "the request asks again after the change"
        );
        hold.release();
        // The held download now ends; give it the time it would need to store its bytes.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(&*session.media().cached(avatar).await?.value.bytes, b"new");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_first_avatar_is_announced_by_its_source_though_none_was_held() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, other) = accounts(&f).await?;
        let user = other.account().user();
        let mut changed = session.media().changed_sources();
        f.server()
            .set_encoded_media(avatar_answer(user, b"first", 200))
            .await?;
        // The pinned backend's avatar_update event, for someone whose avatar was never read.
        change_profile(&f, &session, profile(user, "media-second", Some(b"first"))).await?;
        assert_eq!(changed.recv().await?, MediaSource::UserAvatar { user });
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_download_announces_only_its_own_avatar() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, other) = accounts(&f).await?;
        let user = other.account().user();
        let avatar = MediaSource::UserAvatar { user };
        f.server()
            .set_encoded_media(avatar_answer(user, b"first", 200))
            .await?;
        let mut changed = session.media().changed_sources();
        session.media().fetch(avatar.clone()).await?;
        assert_eq!(changed.recv().await?, avatar);
        assert!(changed.try_recv().is_err(), "nothing else read differently");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
