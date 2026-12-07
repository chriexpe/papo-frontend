//! Unchanged resolved server marks must not refetch history or write the FULL read-point database.

use super::{CHANNEL, FIRST, Fixture, Result, channel, config, signed_in};

#[test]
fn unchanged_mark_on_metadata_refresh_needs_no_history_request_or_durable_update() -> Result {
    let fixture = Fixture::new(config())?;
    fixture.run(async {
        let session = signed_in(&fixture).await?;
        fixture.server().set_read_mark(
            &session.account().user().to_string(), CHANNEL, FIRST, "2026-02-01T00:00:00Z",
        ).await?;
        let previous_generation = session.generation();
        let mut connection = session.subscribe_connection();
        session.reconnect()?;
        super::fixture::wait_for(&mut connection, |status| status.state == papo_sdk::ConnectionState::Online
            && status.generation > previous_generation).await?;
        super::fixture::caught_up(&session, session.generation()).await?;
        let state = session.reading_state(channel()).ok_or("missing reading state")?;
        assert_eq!(state.uploaded_point.map(|point| point.message_id.to_string()).as_deref(), Some(FIRST));
        let database = rusqlite::Connection::open(fixture.profile.path().join("state.sqlite"))?;
        database.execute_batch("CREATE TRIGGER refuse_redundant_mark BEFORE UPDATE OF uploaded_point ON read_points BEGIN SELECT RAISE(ABORT, 'unexpected uploaded-point write'); END;")?;
        let generation = session.generation();
        let before = fixture.server().read_request_counts().await;
        let mut events = session.subscribe_events();
        for _ in 0..3 {
            assert!(fixture.server().rename_channel(CHANNEL, "metadata-only").await);
            loop {
                if events.next().await?.value.kind() == "channel_update" { break; }
            }
        }
        assert_eq!(session.generation(), generation);
        let after = fixture.server().read_request_counts().await;
        assert_eq!(after.history_pages, before.history_pages);
        assert_eq!(after.uploads, before.uploads);
        database.execute_batch("DROP TRIGGER refuse_redundant_mark;")?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn unresolved_mark_is_conservative_while_live_channel_deletion_overtakes_its_page() -> Result {
    let fixture = Fixture::new(config())?;
    fixture.run(async {
        // An empty channel has no head to overlap. Its only page request resolves the mark.
        let empty = fixture.server().create_channel("remote-mark").await?;
        let id = empty.id.ok_or("missing fixture channel")?;
        let channel = id.parse()?;
        let session = signed_in(&fixture).await?;
        let previous = session.generation();
        super::fixture::caught_up(&session, previous).await?;
        let absent = papo_sdk::Uuid::from_u128(700).to_string();
        fixture
            .server()
            .set_read_mark(
                &session.account().user().to_string(),
                &id,
                &absent,
                "2026-02-01T00:00:00Z",
            )
            .await?;
        let mut page = fixture
            .server()
            .hold_next_rest("GET", &format!("/channels/{id}/messages"))
            .await?;
        let mut connection = session.subscribe_connection();
        session.reconnect()?;
        let generation = super::fixture::wait_for(&mut connection, |status| {
            status.state == papo_sdk::ConnectionState::Online && status.generation > previous
        })
        .await?
        .generation;
        page.wait_started().await?;
        let state = session
            .reading_state(channel)
            .ok_or("missing reading state")?;
        assert_eq!(state.unread_count, papo_sdk::UnreadCount::AtLeast(0));
        assert!(state.first_unread.is_none());
        let mut resources = session.subscribe_resources();
        assert!(fixture.server().delete_channel(&id).await);
        resources
            .wait_for(|snapshot| snapshot.channels.get(channel).is_none())
            .await?;
        page.release();
        super::fixture::caught_up(&session, generation).await?;
        assert!(session.reading_state(channel).is_none());
        assert_eq!(session.generation(), generation);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn forbidden_mark_readback_seals_only_its_channel_and_keeps_the_connection_online() -> Result {
    let fixture = Fixture::new(config())?;
    fixture.run(async {
        let id = fixture
            .server()
            .create_channel("forbidden-mark")
            .await?
            .id
            .ok_or("missing fixture channel")?;
        let denied = id.parse()?;
        let session = signed_in(&fixture).await?;
        let previous = session.generation();
        super::fixture::caught_up(&session, previous).await?;
        fixture
            .server()
            .set_read_mark(
                &session.account().user().to_string(),
                &id,
                &papo_sdk::Uuid::from_u128(801).to_string(),
                "2026-02-01T00:00:00Z",
            )
            .await?;
        fixture
            .server()
            .fail_next_rest("GET", &format!("/channels/{id}/messages"), 403)
            .await?;
        let mut connection = session.subscribe_connection();
        session.reconnect()?;
        let generation = super::fixture::wait_for(&mut connection, |status| {
            status.state == papo_sdk::ConnectionState::Online && status.generation > previous
        })
        .await?
        .generation;
        super::fixture::caught_up(&session, generation).await?;
        assert_eq!(session.generation(), generation);
        assert!(matches!(
            session.history(denied).await,
            Err(papo_sdk::HistoryError::Closed(
                papo_sdk::HistoryClosedReason::Forbidden
            ))
        ));
        assert!(session.reading_state(denied).is_none());
        assert!(session.history(channel()).await.is_ok());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn paging_in_a_previously_unresolved_mark_updates_the_durable_read_point() -> Result {
    let mut scenario = config();
    scenario.history[0].count = 151;
    scenario.history[0].equal_timestamp_count = 151;
    let fixture = Fixture::new(scenario)?;
    fixture.run(async {
        let session = signed_in(&fixture).await?;
        fixture
            .server()
            .set_read_mark(
                &session.account().user().to_string(),
                CHANNEL,
                FIRST,
                "2026-02-01T00:00:00Z",
            )
            .await?;
        let previous = session.generation();
        let mut connection = session.subscribe_connection();
        session.reconnect()?;
        super::fixture::wait_for(&mut connection, |status| {
            status.state == papo_sdk::ConnectionState::Online && status.generation > previous
        })
        .await?;
        let handle = session.history(channel()).await?;
        let newest = handle
            .page(papo_api::HistoryQuery {
                limit: Some(100),
                ..Default::default()
            })
            .await?;
        assert!(newest.has_more);
        let current = session
            .reading_state(channel())
            .ok_or("missing reading state")?;
        assert!(current.uploaded_point.is_none());
        assert_eq!(current.unread_count, papo_sdk::UnreadCount::AtLeast(0));
        let mut reading = session.subscribe_reading();
        handle
            .page(papo_api::HistoryQuery {
                cursor: newest.next_cursor.as_ref(),
                limit: Some(100),
                ..Default::default()
            })
            .await?;
        let first = FIRST.parse::<papo_sdk::Uuid>()?;
        let state = super::reading(&mut reading, |state| {
            state
                .uploaded_point
                .is_some_and(|key| key.message_id == first)
        })
        .await?;
        assert_eq!(state.uploaded_point.unwrap().message_id, first);
        let database = rusqlite::Connection::open(fixture.profile.path().join("state.sqlite"))?;
        let stored: Vec<u8> = database.query_row(
            "SELECT uploaded_point FROM read_points WHERE channel_id=?1",
            [channel().as_bytes().as_slice()],
            |row| row.get(0),
        )?;
        let mark: serde_json::Value = serde_json::from_slice(&stored)?;
        assert_eq!(mark["message_id"].as_str(), Some(FIRST));
        assert!(mark["created_at_us"].as_i64().is_some());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
