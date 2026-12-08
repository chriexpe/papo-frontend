//! Many unread channels, held REST and an explicit gateway burst measure bounded reconnect behavior.

use super::fixture::{self, Result};
use papo_sdk::{Client, ConnectionState};
use papo_test_server::{Config, TestServer};
use std::time::{Duration, Instant};

pub async fn run(client: &Client, count: usize, paced: bool) -> Result {
    let server = TestServer::start(Config {
        history: (0..count).map(|index| fixture::seed(index, 2)).collect(),
        ..Config::default()
    })
    .await?;
    let result = exercise(client, &server, count, paced).await;
    let stopped = server.shutdown().await;
    result?;
    stopped?;
    Ok(())
}
async fn exercise(client: &Client, server: &TestServer, count: usize, paced: bool) -> Result {
    let session = fixture::sign_in(client, server).await?;
    catch_up(&session).await?;
    // Keep the highest-numbered conversation open throughout the disconnect.
    let chosen = count - 1;
    let selected = session
        .history(fixture::seed(chosen, 1).channel_id.parse()?)
        .await?;
    let mut updates = selected.subscribe().await?.updates;
    let previous = session.generation();
    let mut connection = session.subscribe_connection();
    server.set_gateway_accepting(false).await;
    server.disconnect_gateways();
    loop {
        if matches!(
            connection.borrow_and_update().state,
            ConnectionState::Backoff { .. }
        ) {
            break;
        }
        connection.changed().await?;
    }
    seed_offline(server, count).await?;
    let (mut delays, blocked) = hold_pages(server, count, paced).await?;
    let before = server.read_request_counts().await;
    let started = Instant::now();
    server.set_gateway_accepting(true).await;
    session.reconnect()?;
    let gateway = gateway_burst(server, paced, blocked);
    let ready = async {
        fixture::online(&session, Some(previous)).await?;
        Ok::<_, Box<dyn std::error::Error>>(started.elapsed())
    };
    let selected_ready =
        async {
            let base: papo_sdk::Uuid = fixture::seed(chosen, 1).first_message_id.parse()?;
            let newest = papo_sdk::Uuid::from_u128(base.as_u128() + 1400).to_string();
            updates.wait_for(|update| matches!(update, papo_sdk::HistoryUpdate::Reset(snap)
            if snap.generation > previous && snap.server_live_complete
            && snap.messages.last().and_then(|m| m.id.as_deref()) == Some(newest.as_str())
        )).await?;
            Ok::<_, Box<dyn std::error::Error>>(started.elapsed())
        };
    let ((), online, selected_at) = tokio::try_join!(gateway, ready, selected_ready)?;
    catch_up(&session).await?;
    while let Some(result) = delays.join_next().await {
        result??;
    }
    let after = server.read_request_counts().await;
    println!(
        "{}",
        serde_json::json!({ "scenario": "reconnect_readiness", "channels": count,
        "history_pages": after.history_pages - before.history_pages, "pin_lists": after.pin_lists - before.pin_lists,
        "online_us": online.as_micros(), "selected_current_us": selected_at.as_micros(),
        "selected_usable_online_us": selected_at.max(online).as_micros() })
    );
    if paced {
        assert!(online < Duration::from_secs(1), "online took {online:?}");
    }
    assert_eq!(after.pin_lists - before.pin_lists, count);
    assert!(after.history_pages - before.history_pages <= count * 4);
    assert_eq!(after.uploads, 0);
    for index in 0..count {
        let state = session
            .reading_state(fixture::seed(index, 1).channel_id.parse()?)
            .ok_or("missing unread state")?;
        assert!(matches!(
            state.unread_count,
            papo_sdk::UnreadCount::AtLeast(_)
        ));
    }
    assert_eq!(
        session
            .history_diagnostics()
            .await?
            .work
            .reconnect_overflows,
        0
    );
    fixture::report(
        &session,
        if paced {
            "paced_unread_reconnect"
        } else {
            "unread_reconnect_900_events"
        },
        count,
        started,
    )
    .await?;
    Ok(())
}

type HeldPages = (
    tokio::task::JoinSet<std::result::Result<(), papo_test_server::Error>>,
    Option<papo_test_server::RestHold>,
);

async fn hold_pages(server: &TestServer, count: usize, paced: bool) -> Result<HeldPages> {
    let mut delays = tokio::task::JoinSet::new();
    let mut blocked = None;
    for index in 0..if paced { count } else { 1 } {
        let path = format!("/channels/{}/messages", fixture::seed(index, 1).channel_id);
        let mut hold = server.hold_next_rest("GET", &path).await?;
        if paced {
            delays.spawn(async move {
                hold.wait_started().await?;
                tokio::time::sleep(Duration::from_millis(100)).await;
                hold.release();
                Ok::<_, papo_test_server::Error>(())
            });
        } else {
            blocked = Some(hold);
        }
    }
    Ok((delays, blocked))
}

async fn seed_offline(server: &TestServer, count: usize) -> Result {
    for index in 0..count {
        let mut burst = fixture::seed(index, 401);
        let first: papo_sdk::Uuid = burst.first_message_id.parse()?;
        burst.first_message_id = papo_sdk::Uuid::from_u128(first.as_u128() + 1000).to_string();
        burst.first_created_at = "2026-01-02T00:00:00.123456Z".into();
        server.seed_history(burst).await?;
    }
    Ok(())
}

async fn gateway_burst(
    server: &TestServer,
    paced: bool,
    mut blocked: Option<papo_test_server::RestHold>,
) -> Result {
    if let Some(hold) = &mut blocked {
        hold.wait_started().await?;
    }
    let events = if paced { 200 } else { 900 };
    let mut pace = tokio::time::interval(Duration::from_millis(5));
    for index in 0..events {
        if paced {
            pace.tick().await;
        } else if index % 32 == 31 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        server
            .emit_event(serde_json::from_value(serde_json::json!({
                "type":"typing", "is_typing":true, "channel_id":fixture::seed(0, 1).channel_id,
                "user_id":papo_sdk::Uuid::from_u128(999).to_string(),
            }))?)
            .await?;
    }
    if let Some(hold) = blocked {
        hold.release();
    }
    Ok(())
}

async fn catch_up(session: &papo_sdk::Session) -> Result {
    while session.history_diagnostics().await?.work.catchup_generation < session.generation().get()
    {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    Ok(())
}
