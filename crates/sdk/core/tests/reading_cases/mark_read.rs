//! Marking every channel read at once, or one channel, goes through the read points and
//! uploads visible reports use, for a channel whose timeline is open and for one no timeline
//! opened.

use papo_sdk::UnreadCount;

use super::{Fixture, Result, channel, config, history, id, reading, signed_in};

#[test]
fn an_open_channel_is_marked_to_its_newest_message_and_uploads_once() -> Result {
    let fixture = Fixture::new(config())?;
    fixture.run(async {
        let session = signed_in(&fixture).await?;
        let snapshot = history(&session).await?;
        let mut changes = session.subscribe_reading();
        let newest = id(&snapshot, 9);
        assert_eq!(session.mark_all_read().await?, 1);
        let state = session.reading_state(channel()).ok_or("no read state")?;
        assert_eq!(
            state.local_point.map(|point| point.message_id),
            Some(newest)
        );
        assert_eq!(state.unread_count, UnreadCount::Exact(0));
        reading(&mut changes, |state| {
            state
                .uploaded_point
                .is_some_and(|point| point.message_id == newest)
        })
        .await?;
        assert_eq!(fixture.server().read_request_counts().await.uploads, 1);
        // Nothing is left to mark.
        assert_eq!(session.mark_all_read().await?, 0);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn a_channel_no_timeline_opened_is_marked_to_its_newest_message() -> Result {
    let fixture = Fixture::new(config())?;
    fixture.run(async {
        let session = signed_in(&fixture).await?;
        let mut changes = session.subscribe_reading();
        reading(&mut changes, |state| {
            !matches!(
                state.unread_count,
                UnreadCount::Exact(0) | UnreadCount::AtLeast(0)
            )
        })
        .await?;
        assert_eq!(session.mark_all_read().await?, 1);
        let state = session.reading_state(channel()).ok_or("no read state")?;
        assert!(state.local_point.is_some());
        assert!(matches!(
            state.unread_count,
            UnreadCount::Exact(0) | UnreadCount::AtLeast(0)
        ));
        let marked = state.local_point;
        reading(&mut changes, |state| state.uploaded_point == marked).await?;
        assert_eq!(fixture.server().read_request_counts().await.uploads, 1);
        // The mark is the channel's newest message, as its history shows it.
        let snapshot = history(&session).await?;
        assert_eq!(marked.map(|point| point.message_id), Some(id(&snapshot, 9)));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn a_message_that_arrived_live_is_marked_too() -> Result {
    let fixture = Fixture::new(config())?;
    fixture.run(async {
        let session = signed_in(&fixture).await?;
        let snapshot = history(&session).await?;
        assert_eq!(session.mark_all_read().await?, 1);
        let live = "70000000-0000-4000-8000-0000000000ff";
        fixture
            .server()
            .publish_message(papo_sdk::Message {
                id: Some(live.into()),
                channel_id: Some(super::CHANNEL.into()),
                author_id: Some("20000000-0000-4000-8000-000000000001".into()),
                content: Some("new".into()),
                created_at: Some("2026-01-02T00:00:00.000000Z".into()),
                ..papo_sdk::Message::default()
            })
            .await?;
        let history_handle = session.history(channel()).await?;
        let subscription = history_handle.subscribe().await?;
        let mut updates = subscription.updates;
        let mut held = subscription.snapshot.messages.len();
        while held <= snapshot.messages.len() {
            updates.changed().await?;
            if let papo_sdk::HistoryUpdate::Reset(current) = &*updates.borrow_and_update() {
                held = current.messages.len();
            }
        }
        // The channel list's head is from before the message; the history holds it.
        assert_eq!(session.mark_all_read().await?, 1);
        let state = session.reading_state(channel()).ok_or("no read state")?;
        assert_eq!(
            state
                .local_point
                .map(|point| point.message_id.to_string())
                .as_deref(),
            Some(live)
        );
        assert_eq!(state.unread_count, UnreadCount::Exact(0));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn one_channel_is_marked_and_an_unknown_one_is_not() -> Result {
    let fixture = Fixture::new(config())?;
    fixture.run(async {
        let session = signed_in(&fixture).await?;
        let snapshot = history(&session).await?;
        let mut changes = session.subscribe_reading();
        let newest = id(&snapshot, 9);
        let unknown = super::Uuid::from_u128(0xff);
        assert!(!session.mark_channel_read(unknown).await?);
        assert!(session.mark_channel_read(channel()).await?);
        let state = session.reading_state(channel()).ok_or("no read state")?;
        assert_eq!(
            state.local_point.map(|point| point.message_id),
            Some(newest)
        );
        assert_eq!(state.unread_count, UnreadCount::Exact(0));
        reading(&mut changes, |state| {
            state
                .uploaded_point
                .is_some_and(|point| point.message_id == newest)
        })
        .await?;
        assert_eq!(fixture.server().read_request_counts().await.uploads, 1);
        // Already read: nothing to mark.
        assert!(!session.mark_channel_read(channel()).await?);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
