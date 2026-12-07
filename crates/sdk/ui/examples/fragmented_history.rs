//! Real SQLite retention and reconnect with separated cursor windows.
//! Run `cargo run -p papo-sdk-ui --example fragmented_history -- 10000 fragmented`.
//! Compare with `100000` rows and the same-size contiguous control (`contiguous`).

#[path = "fragmented_history/evidence.rs"]
mod evidence;
#[allow(dead_code)]
#[path = "history_cost/fixture.rs"]
mod fixture;

use fixture::Result;
use papo_sdk::{
    Client, ClientConfig, DataRoot, HistoryCursor, HistoryHandle, HistoryQuery, HistorySource,
    HistoryUpdate, MessageKey, Session, Uuid, secret::test_store::ScriptedSecretStore,
};
use papo_test_server::{Config, HistorySeed, TestServer};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn main() -> Result {
    let mut args = std::env::args().skip(1);
    let count = args.next().ok_or("row count required")?.parse()?;
    let windows = match count {
        10_000 => 40,
        100_000 => 160,
        _ => return Err("expected 10000 or 100000 rows".into()),
    };
    let stride = match args.next().as_deref() {
        Some("fragmented") => count / windows,
        Some("contiguous") => 100,
        _ => return Err("expected fragmented or contiguous".into()),
    };
    let profile = tempfile::tempdir()?;
    let root = DataRoot::new(profile.path());
    let mut config = ClientConfig {
        insecure_loopback: true,
        ..ClientConfig::default()
    };
    config.disk.bytes = 2 * 1024 * 1024;
    config.disk.maintenance_interval = Duration::from_hours(1);
    let mut client = Client::open(
        root.clone(),
        Arc::new(ScriptedSecretStore::default()),
        config,
    )?;
    let result = client.block_on(async {
        let seed = fixture::seed(0, count);
        let server = TestServer::start(Config {
            history: vec![seed.clone()],
            ..Config::default()
        })
        .await?;
        let run = tokio::time::timeout(
            Duration::from_mins(15),
            exercise(&client, &root, &server, &seed, windows, stride),
        )
        .await;
        server.shutdown().await?;
        run?
    });
    let stopped = client.shutdown()?;
    assert!(stopped.reads_drained && stopped.state.finished && stopped.shared.finished);
    result??;
    Ok(())
}

// Derive a cursor from the public seed recipe without allocating another 100k payloads.
fn cursor(seed: &HistorySeed, index: usize) -> Result<HistoryCursor> {
    let first = MessageKey::parse(&seed.first_created_at, &seed.first_message_id)?;
    Ok(MessageKey {
        created_at_us: first.created_at_us
            + i64::try_from(index / seed.equal_timestamp_count)?
                * i64::try_from(seed.timestamp_step_us)?,
        message_id: Uuid::from_u128(first.message_id.as_u128() + index as u128),
    }
    .to_cursor()?)
}

async fn exercise(
    client: &Client,
    root: &DataRoot,
    server: &TestServer,
    seed: &HistorySeed,
    windows: usize,
    stride: usize,
) -> Result {
    let session = fixture::sign_in(client, server).await?;
    let history = session.history(seed.channel_id.parse()?).await?;
    let mut watch = history.subscribe().await?.updates;
    watch.wait_for(|update| matches!(update, HistoryUpdate::Reset(s) if s.server_live_complete && s.pins.is_some())).await?;
    let cache = root.account_cache(session.account());
    let started = Instant::now();
    let anchors = load(&history, &cache, seed, windows, stride).await?;
    retained_hits(&history, seed, &anchors, "before_trim").await?;
    let deleted = mutate(&session, server, seed, &anchors).await?;
    trim(client, &history, &cache, windows, &deleted).await?;
    retained_hits(&history, seed, &anchors, "after_trim").await?;
    reconnect(&session, &history, server, seed, &cache, &deleted).await?;
    probe(&history, server, seed, &anchors).await?;
    fixture::report(&session, "history_layout_retention", seed.count, started).await
}

async fn load(
    history: &HistoryHandle,
    cache: &std::path::Path,
    seed: &HistorySeed,
    windows: usize,
    stride: usize,
) -> Result<Vec<usize>> {
    let started = Instant::now();
    let anchors: Vec<_> = (0..windows)
        .map(|i| seed.count - 100 - i * stride)
        .collect();
    let mut fetched = 0;
    for anchor in &anchors {
        let boundary = cursor(seed, *anchor)?;
        let page = history
            .page(HistoryQuery {
                cursor: Some(&boundary),
                limit: Some(100),
                ..HistoryQuery::default()
            })
            .await?;
        assert_eq!(page.messages.len(), 100);
        assert_eq!(
            page.messages.first().and_then(|m| m.id.as_deref()),
            Some(cursor(seed, *anchor - 1)?.id.as_str())
        );
        assert_eq!(
            page.messages.last().and_then(|m| m.id.as_deref()),
            Some(cursor(seed, *anchor - 100)?.id.as_str())
        );
        fetched += usize::from(page.source == HistorySource::Server);
    }
    assert_eq!(fetched, windows);
    let loaded = history.subscribe().await?.snapshot;
    assert_eq!(loaded.messages.len(), windows * 100 + 100);
    println!(
        "{}",
        serde_json::json!({"stage":"load","seeded":seed.count,"windows":windows,"stride":stride,"server_pages":fetched,"served":windows*100,"elapsed_us":started.elapsed().as_micros()})
    );
    evidence::state(cache, &loaded, "loaded")?;
    Ok(anchors)
}

async fn mutate(
    session: &Session,
    server: &TestServer,
    seed: &HistorySeed,
    anchors: &[usize],
) -> Result<Vec<Uuid>> {
    // Each deletion is isolated inside a known run; tombstones must survive prefix reclamation.
    let mut events = session.subscribe_events();
    let mut deleted = Vec::new();
    for anchor in anchors.iter().step_by(4) {
        let id = cursor(seed, *anchor - 50)?.id;
        assert!(server.delete_message(&id).await?);
        fixture::event(&mut events, "message_delete").await?;
        deleted.push(id.parse::<Uuid>()?);
    }
    let target = cursor(seed, anchors[0] - 10)?.id;
    let before = session.history_diagnostics().await?.work;
    let mut samples = Vec::new();
    for n in 1..=31 {
        let started = Instant::now();
        server
            .set_message_reaction(
                &target,
                serde_json::from_value(serde_json::json!({"unicode":"x","count":n}))?,
            )
            .await?;
        fixture::event(&mut events, "react_update").await?;
        samples.push(started.elapsed().as_micros());
    }
    samples.sort_unstable();
    let after = session.history_diagnostics().await?.work;
    println!(
        "{}",
        serde_json::json!({"stage":"reaction","samples":31,"p50_us":samples[15],"p95_us":samples[29],
      "persisted_rows":after.persisted_rows-before.persisted_rows,"persisted_bytes":after.persisted_bytes-before.persisted_bytes,
      "publication_entries":after.publication_entries-before.publication_entries})
    );
    Ok(deleted)
}

async fn trim(
    client: &Client,
    history: &HistoryHandle,
    cache: &std::path::Path,
    windows: usize,
    deleted: &[Uuid],
) -> Result {
    let before = client.handle().disk_usage().await?;
    assert!(before.allocated_bytes > before.budget_bytes);
    let started = Instant::now();
    let trimmed = client.handle().trim_disk().await?;
    let elapsed = started.elapsed();
    assert!(trimmed.history_turns > 0 && trimmed.max_history_rows_per_turn <= 80);
    assert!(!trimmed.pressure);
    println!(
        "{}",
        serde_json::json!({"stage":"trim","elapsed_us":elapsed.as_micros(),"before_allocated":before.allocated_bytes,"physical":trimmed})
    );
    let retained = history.subscribe().await?.snapshot;
    assert!(
        !retained.messages.is_empty() && retained.messages.len() < windows * 100 - deleted.len()
    );
    assert!(deleted.iter().all(|id| retained.tombstones.contains(id)));
    evidence::state(cache, &retained, "trimmed")?;
    Ok(())
}

async fn reconnect(
    session: &Session,
    history: &HistoryHandle,
    server: &TestServer,
    seed: &HistorySeed,
    cache: &std::path::Path,
    deleted: &[Uuid],
) -> Result {
    let mut watch = history.subscribe().await?.updates;
    // Reconnect the real loopback socket and add a small suffix available only by REST.
    let previous = session.generation();
    let mut connection = session.subscribe_connection();
    server.set_gateway_accepting(false).await;
    server.disconnect_gateways();
    connection
        .wait_for(|s| matches!(s.state, papo_sdk::ConnectionState::Backoff { .. }))
        .await?;
    let mut extra = seed.clone();
    extra.count = 12;
    extra.first_message_id = cursor(seed, seed.count)?.id;
    extra.first_created_at = "2026-01-02T00:00:00.123456Z".into();
    server.seed_history(extra.clone()).await?;
    let newest = cursor(&extra, 11)?;
    let reads = server.read_request_counts().await;
    let mut hold = server
        .hold_next_rest("GET", &format!("/channels/{}/messages", seed.channel_id))
        .await?;
    let delay = tokio::spawn(async move {
        hold.wait_started().await?;
        tokio::time::sleep(Duration::from_millis(75)).await;
        hold.release();
        Ok::<_, papo_test_server::Error>(())
    });
    let started = Instant::now();
    server.set_gateway_accepting(true).await;
    session.reconnect()?;
    fixture::online(session, Some(previous)).await?;
    let online = started.elapsed();
    watch.wait_for(|u| matches!(u, HistoryUpdate::Reset(s) if s.generation > previous && s.server_live_complete && s.pins.is_some()
        && s.messages.last().and_then(|m| m.id.as_deref()) == Some(newest.id.as_str()))).await?;
    let usable = started.elapsed();
    delay.await??;
    let after = server.read_request_counts().await;
    let snapshot = history.subscribe().await?.snapshot;
    evidence::state(cache, &snapshot, "reconnected")?;
    assert!(deleted.iter().all(|id| snapshot.tombstones.contains(id)));
    println!(
        "{}",
        serde_json::json!({"stage":"reconnect","online_us":online.as_micros(),"current_and_online_us":usable.as_micros(),
       "history_requests":after.history_pages-reads.history_pages,"pin_requests":after.pin_lists-reads.pin_lists})
    );
    Ok(())
}

// Check cache hits without refilling a single evicted window before the reconnect.
async fn retained_hits(
    history: &HistoryHandle,
    seed: &HistorySeed,
    anchors: &[usize],
    stage: &str,
) -> Result {
    let snapshot = history.subscribe().await?.snapshot;
    let coverage = snapshot.coverage()?;
    let mut hits = 0;
    for &anchor in anchors.iter().step_by(anchors.len() / 8) {
        let newest = cursor(seed, anchor - 5)?;
        let oldest = cursor(seed, anchor - 21)?;
        let range = coverage.range(
            Some(MessageKey::from_cursor(&oldest)?),
            Some(MessageKey::from_cursor(&newest)?),
        )?;
        if !range.complete || range.messages.len() != 15 {
            continue;
        }
        let result = history
            .page(HistoryQuery {
                cursor: Some(&newest),
                limit: Some(16),
                ..HistoryQuery::default()
            })
            .await?;
        assert_eq!(result.source, HistorySource::Cache);
        assert_eq!(result.messages.len(), 16);
        hits += 1;
    }
    println!(
        "{}",
        serde_json::json!({"stage":stage,"sampled_windows":8,"retained_cache_hits":hits})
    );
    Ok(())
}

async fn probe(
    history: &HistoryHandle,
    server: &TestServer,
    seed: &HistorySeed,
    anchors: &[usize],
) -> Result {
    let before = server.read_request_counts().await;
    let newest_page = history
        .page(HistoryQuery {
            limit: Some(16),
            ..HistoryQuery::default()
        })
        .await?;
    assert_eq!(newest_page.source, HistorySource::Cache);
    assert_eq!(newest_page.messages.len(), 16);
    let mut hits = 0;
    let mut delivered_rows = 0;
    for &anchor in anchors.iter().step_by(anchors.len() / 8) {
        let boundary = cursor(seed, anchor - 5)?;
        let page = history
            .page(HistoryQuery {
                cursor: Some(&boundary),
                limit: Some(16),
                ..HistoryQuery::default()
            })
            .await?;
        hits += usize::from(page.source == HistorySource::Cache);
        delivered_rows += page.messages.len();
        for (i, message) in page.messages.iter().enumerate() {
            assert_eq!(
                message.id.as_deref(),
                Some(cursor(seed, anchor - 6 - i)?.id.as_str())
            );
        }
    }
    assert_eq!(delivered_rows, 128);
    let final_reads = server.read_request_counts().await;
    assert_eq!(final_reads.history_pages - before.history_pages, 8 - hits);
    println!(
        "{}",
        serde_json::json!({"stage":"sampled_pages","historical_cache_hits":hits,"historical_requests":8-hits,"historical_served_rows":delivered_rows,"newest_cache_hits":1,"newest_served_rows":16})
    );
    Ok(())
}
