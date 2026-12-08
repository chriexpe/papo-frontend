//! Public idle timeline streams retain typed closure after access loss, replacement and removal.

use papo_sdk::{HistoryClosedReason, HistoryError};
use papo_sdk_ui::{Timeline, TimelineDirection, TimelineError};
use papo_test_server::{Failure, RestStep};

use super::support::{CHANNEL, Fixture, Result, channel, closed, config, ids, login, online};

fn access_refusal(expected: HistoryClosedReason) -> Result {
    let path = format!("/channels/{CHANNEL}/messages");
    let rest = if expected == HistoryClosedReason::NotFound {
        vec![
            RestStep {
                method: "GET".into(),
                path: path.clone(),
                delay_ms: 0,
                failure: None,
            },
            RestStep {
                method: "GET".into(),
                path,
                delay_ms: 0,
                failure: Some(Failure {
                    status: 404,
                    slug: "not-found".into(),
                }),
            },
        ]
    } else {
        vec![]
    };
    let fixture = Fixture::new(80, rest)?;
    fixture.run(async {
        let session = fixture.signed_in("timeline-refused").await?;
        let timeline = Timeline::live(session.clone(), channel(), config()).await?;
        let mut idle = timeline.subscribe()?;
        assert_eq!(ids(&idle).len(), 4);
        if expected == HistoryClosedReason::Forbidden {
            fixture.server().set_channel_readable(&session.account().user().to_string(), CHANNEL, false).await?;
        }
        let result = timeline.paginate(TimelineDirection::Older).await;
        assert!(matches!(result,
            Err(TimelineError::History(HistoryError::Closed(reason)) | TimelineError::Closed(reason)) if reason == expected));
        assert_eq!(closed(&mut idle).await?, expected);
        assert!(matches!(timeline.subscribe(), Err(TimelineError::Closed(reason)) if reason == expected));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn public_idle_stream_closes_forbidden_and_evicted_history_cannot_be_resubscribed() -> Result {
    access_refusal(HistoryClosedReason::Forbidden)
}

#[test]
fn public_idle_stream_closes_not_found_and_evicted_history_cannot_be_resubscribed() -> Result {
    access_refusal(HistoryClosedReason::NotFound)
}

#[test]
fn public_idle_streams_close_on_account_replacement_then_removal_without_retargeting() -> Result {
    let fixture = Fixture::new(12, vec![])?;
    fixture.run(async {
        let first = fixture.signed_in("timeline-replace").await?;
        let old = Timeline::live(first.clone(), channel(), config()).await?;
        let mut idle = old.subscribe()?;
        let first_generation = idle.generation;
        let auth = fixture.client().handle().auth(first.account().server())?;
        let current = login(&auth, "timeline-replace").await?;
        online(&current).await?;
        assert_eq!(current.account(), first.account());
        assert_ne!(current.generation(), first_generation);
        assert_eq!(closed(&mut idle).await?, HistoryClosedReason::AccountClosed);
        assert!(matches!(
            old.subscribe(),
            Err(TimelineError::Closed(HistoryClosedReason::AccountClosed))
        ));
        let fresh = Timeline::live(current.clone(), channel(), config()).await?;
        let mut fresh_idle = fresh.subscribe()?;
        assert_eq!(fresh_idle.generation, current.generation());
        assert_eq!(ids(&fresh_idle).len(), 4);
        fixture
            .client()
            .handle()
            .remove_account(current.account())
            .await?;
        assert_eq!(
            closed(&mut fresh_idle).await?,
            HistoryClosedReason::AccountClosed
        );
        assert!(matches!(
            fresh.subscribe(),
            Err(TimelineError::Closed(HistoryClosedReason::AccountClosed))
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn message_watch_outlives_its_window_and_stops_on_deletion_or_account_replacement() -> Result {
    use futures_util::{FutureExt, StreamExt};
    use papo_sdk::MessageKey;

    let fixture = Fixture::new(12, vec![])?;
    fixture.run(async {
        let first = fixture.signed_in("source-watch").await?;
        let window = Timeline::live(first.clone(), channel(), config()).await?;
        let key = MessageKey::from_message(&fixture.messages[11])?;
        let other_key = MessageKey::from_message(&fixture.messages[10])?;
        let source = window.follow_message(key).await?;
        let other = window.follow_message(other_key).await?;
        futures_util::pin_mut!(source, other);
        drop(window);
        assert_eq!(
            MessageKey::from_message(source.next().await.ok_or("missing source")?.as_ref())?,
            key
        );
        assert!(other.next().await.is_some());
        let edited_at = "2026-01-01T03:00:00.123456Z";
        fixture
            .server()
            .edit_message(&key.message_id.to_string(), "updated", edited_at)
            .await?;
        assert_eq!(
            source
                .next()
                .await
                .ok_or("missing edit")?
                .edited_at
                .as_deref(),
            Some(edited_at)
        );
        assert!(other.next().now_or_never().is_none());
        assert!(
            fixture
                .server()
                .delete_message(&key.message_id.to_string())
                .await?
        );
        // An edit publishes content and embeds separately. Either both snapshots
        // or their coalesced result may precede the terminal delete.
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while let Some(last_edit) = source.next().await {
                assert_eq!(last_edit.edited_at.as_deref(), Some(edited_at));
            }
        })
        .await?;
        let auth = fixture.client().handle().auth(first.account().server())?;
        let replacement = login(&auth, "source-watch").await?;
        online(&replacement).await?;
        assert!(other.next().await.is_none());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
