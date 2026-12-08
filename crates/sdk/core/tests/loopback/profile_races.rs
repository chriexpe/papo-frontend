//! Profile response ordering under unrelated updates and invalidation of the same person.
//! Normal batching, storage and generation contracts are exercised by the profile suite.

use super::{
    AvatarUpdateEvent, ClientError, Config, Fixture, KnownEvent, Result, Uuid, profile, resources,
    signed_in,
};

#[test]
fn held_profile_merges_over_an_unrelated_live_channel_update() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let target = profile(59);
        let user = Uuid::parse_str(target.id.as_deref().unwrap())?;
        fixture.server().set_profile(target).await?;
        let channel = fixture.server().create_channel("before").await?;
        let channel = Uuid::parse_str(channel.id.as_deref().unwrap())?;
        let session = signed_in(&fixture, "profile-held").await?;
        let mut snapshots = session.subscribe_resources();
        let mut hold = fixture
            .server()
            .hold_next_rest("POST", "/users/profile_batch")
            .await?;
        let worker = session.clone();
        let pending = tokio::spawn(async move { worker.profiles(&[user]).await });
        hold.wait_started().await?;
        let start = std::time::Instant::now();
        assert!(
            fixture
                .server()
                .rename_channel(&channel.to_string(), "after")
                .await
        );
        let update = resources(&mut snapshots, |image| {
            image
                .channels
                .get(channel)
                .and_then(|row| row.name.as_deref())
                == Some("after")
        });
        let (delay, released_at) =
            tokio::join!(async { update.await.map(|_| start.elapsed()) }, async {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                let elapsed = start.elapsed();
                hold.release();
                elapsed
            });
        let delay = delay?;
        eprintln!(
            "channel_update_us={} held_profile_us={}",
            delay.as_micros(),
            released_at.as_micros()
        );
        let response = pending.await??;
        let merged = snapshots.borrow().clone();
        assert_eq!(response.value.len(), 1);
        assert!(merged.profiles.get(user).is_some());
        assert_eq!(
            merged.channels.get(channel).unwrap().name.as_deref(),
            Some("after")
        );
        assert!(
            delay < released_at,
            "channel update waited for the held profile"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn first_profile_response_is_fenced_by_a_live_avatar_change_even_without_cached_metadata() -> Result
{
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let old = profile(61);
        let id = Uuid::parse_str(old.id.as_deref().unwrap())?;
        fixture.server().set_profile(old.clone()).await?;
        let session = signed_in(&fixture, "held-avatar").await?;
        let mut changes = session.media().changed_sources();
        let mut hold = fixture
            .server()
            .hold_next_rest("POST", "/users/profile_batch")
            .await?;
        let worker = session.clone();
        let pending = tokio::spawn(async move { worker.profiles(&[id]).await });
        hold.wait_started().await?;
        let mut next = old;
        next.description = Some("new detail".into());
        fixture.server().set_profile(next).await?;
        fixture
            .server()
            .emit_event(KnownEvent::AvatarUpdate(Box::new(AvatarUpdateEvent {
                user_id: id.to_string(),
            })))
            .await?;
        assert_eq!(
            changes.recv().await?,
            papo_sdk::MediaSource::UserAvatar { user: id }
        );
        hold.release();
        assert!(matches!(pending.await?, Err(ClientError::Superseded)));
        assert!(
            session
                .subscribe_resources()
                .borrow()
                .profiles
                .get(id)
                .is_none()
        );
        let latest = session.profiles(&[id]).await?;
        assert_eq!(latest.value[0].description.as_deref(), Some("new detail"));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn held_profile_cannot_publish_over_two_changes_to_the_requested_user() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let previous = profile(92);
        let user = previous.id.as_deref().unwrap().parse()?;
        fixture.server().set_profile(previous.clone()).await?;
        let session = signed_in(&fixture, "profile-person").await?;
        session.profiles(&[user]).await?;
        observe_nickname(&fixture, &session, user, "initial").await?;
        assert!(
            session
                .subscribe_resources()
                .borrow()
                .profiles
                .get(user)
                .is_none()
        );
        let mut stale = previous;
        stale.description = Some("obsolete".into());
        fixture.server().set_profile(stale).await?;
        let mut hold = fixture
            .server()
            .hold_next_rest("POST", "/users/profile_batch")
            .await?;
        let worker = session.clone();
        let pending = tokio::spawn(async move { worker.profiles(&[user]).await });
        hold.wait_started().await?;
        observe_nickname(&fixture, &session, user, "updated").await?;
        observe_nickname(&fixture, &session, user, "initial").await?;
        hold.release();
        assert!(matches!(pending.await?, Err(ClientError::Superseded)));
        assert!(
            session
                .subscribe_resources()
                .borrow()
                .profiles
                .get(user)
                .is_none()
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

async fn observe_nickname(
    fixture: &Fixture,
    session: &papo_sdk::Session,
    user: Uuid,
    nickname: &str,
) -> Result {
    let mut snapshots = session.subscribe_resources();
    fixture
        .server()
        .emit_event(KnownEvent::PresenceUpdate(Box::new(
            papo_api::gateway::PresenceUpdateEvent {
                user_id: user.to_string(),
                status: "online".into(),
                nickname: Some(nickname.into()),
                ..Default::default()
            },
        )))
        .await?;
    resources(&mut snapshots, |image| {
        image
            .users
            .get(user)
            .is_some_and(|row| row.nickname.as_deref() == Some(nickname))
    })
    .await?;
    Ok(())
}

#[test]
fn a_held_cold_profile_cannot_reinsert_a_person_admitted_and_removed_during_the_request() -> Result
{
    use papo_sdk::operations::MetadataScope;
    use serde_json::json;
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let profile = profile(121);
        let id = profile.id.as_deref().unwrap();
        let user = Uuid::parse_str(id)?;
        let session = signed_in(&fixture, "profile-cold-aba").await?;
        let snapshots = session.subscribe_resources();
        assert!(snapshots.borrow().users.get(user).is_none());
        fixture
            .server()
            .queue_operation_response(
                "POST",
                "/users/profile_batch",
                200,
                json!({"profiles": [profile]}),
            )
            .await?;
        let mut hold = fixture
            .server()
            .hold_next_rest("POST", "/users/profile_batch")
            .await?;
        let worker = session.clone();
        let pending = tokio::spawn(async move { worker.profiles(&[user]).await });
        hold.wait_started().await?;
        for (rows, present) in [
            (json!([{"id":id,"username":"newer","roles":[]}]), true),
            (json!([]), false),
        ] {
            fixture
                .server()
                .queue_operation_response("POST", "/users/user_summary_batch", 200, rows)
                .await?;
            let result = session
                .operations()
                .refresh_metadata(MetadataScope::Member(user))
                .await?;
            assert_eq!(result.value, papo_sdk::RefreshStatus::Updated);
            assert_eq!(snapshots.borrow().users.get(user).is_some(), present);
        }
        hold.release();
        assert!(matches!(pending.await?, Err(ClientError::Superseded)));
        assert!(snapshots.borrow().users.get(user).is_none());
        assert!(snapshots.borrow().profiles.get(user).is_none());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
