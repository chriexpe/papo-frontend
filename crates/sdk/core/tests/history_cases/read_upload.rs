//! A late read receipt must not write the old incarnation into the regranted channel.
use super::{
    CHANNEL, FIRST, Fixture, Result, channel,
    permission::{account, prepare, restricted, warm},
    wait_event,
};
use papo_sdk::{DataRoot, Message, Uuid};
use papo_test_server::Config;

#[test]
fn read_upload_404_after_regrant_cannot_commit_the_old_point() -> Result {
    late_upload(true)
}

#[test]
fn read_upload_readback_after_regrant_cannot_commit_the_old_point() -> Result {
    late_upload(false)
}

fn late_upload(missing: bool) -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(exercise(&fixture, missing))??;
    fixture.finish()
}

async fn exercise(fixture: &Fixture, missing: bool) -> Result {
    let session = account(fixture, "read-upload-aba").await?;
    prepare(fixture, &[(&session, "read-upload-aba")]).await?;
    let generation = session.generation();
    let history = warm(&session).await?;
    let old = history
        .subscribe()
        .await?
        .snapshot
        .messages
        .back()
        .and_then(|m| m.id.clone())
        .ok_or("missing old target")?;
    let server = fixture.server();
    let read_path = format!("/channels/{CHANNEL}/read");
    let mut held = if missing {
        server.hold_next_request("PUT", &read_path).await?
    } else {
        server.hold_next_rest("GET", "/channels").await?
    };
    assert_eq!(session.mark_all_read().await?, 1);
    held.wait_started().await?;
    // The held successful channel-list answer contains the old target. The newly
    // granted channel's actual authoritative point is an earlier, distinct message.
    server
        .set_read_mark(
            &session.account().user().to_string(),
            CHANNEL,
            FIRST,
            "2026-01-01T00:00:00Z",
        )
        .await?;
    let mut events = session.subscribe_events();
    if missing {
        assert!(server.delete_message(&old).await?);
        wait_event(&mut events, "message_delete").await?;
    }
    server.set_channel(restricted("denied", false)).await?;
    wait_event(&mut events, "channel_update").await?;
    assert!(session.reading_state(channel()).is_none());
    server.set_channel(restricted("granted", true)).await?;
    wait_event(&mut events, "channel_update").await?;
    assert_eq!(generation, session.generation());
    let current = session.history(channel()).await?;
    current.page(papo_sdk::HistoryQuery::default()).await?;
    let db = rusqlite::Connection::open(DataRoot::new(fixture.profile.path()).state())?;
    db.execute_batch("CREATE TABLE witnessed_upload(value BLOB);
            CREATE TRIGGER watch_insert AFTER INSERT ON read_points WHEN NEW.uploaded_point IS NOT NULL
            BEGIN INSERT INTO witnessed_upload VALUES(NEW.uploaded_point); END;
            CREATE TRIGGER watch_update AFTER UPDATE OF uploaded_point ON read_points WHEN NEW.uploaded_point IS NOT NULL
            BEGIN INSERT INTO witnessed_upload VALUES(NEW.uploaded_point); END;")?;
    let fresh = Uuid::from_u128(999_999);
    server
        .publish_message(Message {
            id: Some(fresh.to_string()),
            channel_id: Some(CHANNEL.into()),
            author_id: Some(Uuid::nil().to_string()),
            created_at: Some("2026-01-02T00:00:00Z".into()),
            ..Message::default()
        })
        .await?;
    wait_event(&mut events, "message").await?;
    assert_eq!(
        current
            .subscribe()
            .await?
            .snapshot
            .messages
            .back()
            .and_then(|m| m.id.clone()),
        Some(fresh.to_string())
    );
    assert_eq!(session.mark_all_read().await?, 1);
    let mut reading = session.subscribe_reading();
    held.release();
    // One upload worker owns this channel, so the fresh acknowledgement proves the
    // earlier work finished. The FULL writer's triggers retain even a transient stale write.
    reading
        .wait_for(|image| {
            image
                .channels
                .get(&channel())
                .and_then(|s| s.uploaded_point)
                .is_some_and(|point| point.message_id == fresh)
        })
        .await?;
    let stale:i64=db.query_row("SELECT count(*) FROM witnessed_upload WHERE json_extract(CAST(value AS TEXT),'$.message_id')=?1 OR json_extract(CAST(value AS TEXT),'$.known_point.message_id')=?1",[old],|row|row.get(0))?;
    assert_eq!(
        stale, 0,
        "an obsolete upload completion wrote through the regrant"
    );
    assert_eq!(server.read_request_counts().await.uploads, 2);
    Ok(())
}
