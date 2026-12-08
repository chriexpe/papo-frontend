//! Physical-budget convergence, canonical gap publication and exact pagination after bounded eviction.

#![cfg(feature = "test-support")]
mod fixture;
use fixture::{Fixture, Result, login, register};
use papo_sdk::{HistoryError, HistoryOrder, HistoryQuery, ReadingError, UnixMicros, Uuid};
use papo_test_server::{Config, HistorySeed};

fn seed() -> HistorySeed {
    HistorySeed {
        channel_id: Uuid::from_u128(10_000).to_string(),
        author_id: Uuid::from_u128(999).to_string(),
        first_message_id: Uuid::from_u128(1_000_000).to_string(),
        count: 2000,
        first_created_at: "2026-01-01T00:00:00.123456Z".into(),
        timestamp_step_us: 1,
        equal_timestamp_count: 7,
    }
}

#[test]
fn physical_budget_evicts_oldest_prefixes_publishes_gaps_and_keeps_exact_refetch_boundaries()
-> Result {
    let mut f = Fixture::new(Config {
        history: vec![seed()],
        ..Config::default()
    })?;
    f.config.disk.bytes = 1024 * 1024;
    f.config.disk.maintenance_interval = std::time::Duration::from_hours(1);
    f.reopen()?;
    f.run(async {
        let client = f.client().handle();
        let server = client
            .add_server(&f.server().base_url(), UnixMicros(0))
            .await?
            .id;
        let auth = client.auth(server)?;
        register(&auth, "physical-budget").await?;
        let session = login(&auth, "physical-budget").await?;
        fixture::online(&session).await?;
        let channel = seed().channel_id.parse()?;
        let history = session.history(channel).await?;
        let mut cursor = None;
        loop {
            let page = history
                .page(HistoryQuery {
                    cursor: cursor.as_ref(),
                    limit: Some(100),
                    ..HistoryQuery::default()
                })
                .await?;
            cursor = page.next_cursor;
            if !page.has_more {
                break;
            }
        }
        let mut watch = history.subscribe().await?;
        let before = watch.snapshot.clone();
        assert_eq!(before.messages.len(), 2000);
        assert!(client.disk_usage().await?.pressure);
        let report = client.trim_disk().await?;
        assert!(report.history_turns > 0);
        assert!(report.max_history_rows_per_turn <= 80);
        assert!(report.reclaimed_bytes > 0);
        assert!(!report.pressure);
        let after = history.subscribe().await?.snapshot;
        assert!(after.messages.len() < before.messages.len());
        assert!(!after.messages.is_empty(), "{report:?}");
        assert!(after.version > before.version);
        assert!(!after.chunks[0].oldest_complete);
        assert!(!after.gaps.is_empty());
        assert_eq!(after.tombstones.len(), 0);
        let first = after.messages.front().unwrap();
        let cursor = first.cursor().unwrap();
        let page = history
            .page(HistoryQuery {
                cursor: Some(&cursor),
                order: HistoryOrder::Desc,
                limit: Some(100),
            })
            .await?;
        assert_eq!(page.messages.len(), 100);
        assert!(page.messages.iter().all(|message| message.id != first.id));
        assert!(matches!(
            session
                .reading_observer()
                .report_visible(
                    channel,
                    before.generation,
                    before.version,
                    &[before.messages[0].id.as_deref().unwrap().parse()?],
                    papo_sdk::VisibilityContinuity::Continuous,
                )
                .await,
            Err(ReadingError::History(HistoryError::StaleSnapshot))
        ));
        watch.updates.changed().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn oversized_video_staging_keeps_cached_media_and_history() -> Result {
    use std::io::Read;
    const SOURCE: u64 = 300 * 1024 * 1024;
    let mut f = Fixture::new(Config {
        history: vec![seed()],
        ..Config::default()
    })?;
    f.config.disk.bytes = 256 * 1024 * 1024;
    f.reopen()?;
    f.run(async {
        f.server()
            .set_server_info(papo_api::wire::Server {
                id: Some("00000000-0000-4000-8000-000000000000".into()),
                name: Some("Staging".into()),
                public: Some(true),
                icon_blob: Some("aWNvbg==".into()),
                icon_format: Some("png".into()),
                ..Default::default()
            })
            .await;
        let handle = f.client().handle();
        let server = handle
            .add_server(&f.server().base_url(), UnixMicros(0))
            .await?
            .id;
        let auth = handle.auth(server)?;
        register(&auth, "staging-budget").await?;
        let session = login(&auth, "staging-budget").await?;
        fixture::online(&session).await?;
        let history = session.history(seed().channel_id.parse()?).await?;
        history
            .page(HistoryQuery {
                limit: Some(100),
                ..HistoryQuery::default()
            })
            .await?;
        let before = history.subscribe().await?.snapshot;
        assert!(!before.messages.is_empty());
        session
            .media()
            .fetch(papo_sdk::MediaSource::ServerIcon)
            .await?;
        let stream = (&b"\x00\x00\x00\x20ftypisom"[..])
            .chain(std::io::repeat(7))
            .take(SOURCE);
        let staged = session.outgoing().stage_attachment(stream).await?;
        assert_eq!(staged.size_bytes(), SOURCE);
        let report = handle.trim_disk().await?;
        assert!(report.allocated_bytes > report.budget_bytes);
        assert!(report.staging_bytes >= SOURCE);
        assert!(!report.pressure, "{report:?}");
        assert_eq!((report.media_evictions, report.history_turns), (0, 0));
        let after = history.subscribe().await?.snapshot;
        // Pins and other independent publications may advance the history version.
        // The storage contract preserves the resident rows and their coverage.
        assert_eq!(before.generation, after.generation);
        assert_eq!(before.gaps.len(), after.gaps.len());
        assert!(
            before
                .messages
                .iter()
                .map(|row| &row.id)
                .eq(after.messages.iter().map(|row| &row.id))
        );
        assert_eq!(
            &*session
                .media()
                .cached(papo_sdk::MediaSource::ServerIcon)
                .await?
                .value
                .bytes,
            b"icon"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

/// Deterministic independent contents, including on transparent-compression filesystems.
struct Incompressible(proptest::test_runner::TestRng);

impl std::io::Read for Incompressible {
    fn read(&mut self, dest: &mut [u8]) -> std::io::Result<usize> {
        use proptest::prelude::Rng;
        self.0.fill_bytes(dest);
        Ok(dest.len())
    }
}

#[test]
fn protected_small_sources_across_accounts_do_not_evict_ordinary_cache() -> Result {
    use std::io::Read;
    const SOURCE: u64 = 80 * 1024 * 1024;
    let mut f = Fixture::new(Config {
        history: vec![seed()],
        ..Config::default()
    })?;
    f.config.disk.bytes = 256 * 1024 * 1024;
    f.reopen()?;
    f.run(async {
        f.server()
            .set_server_info(papo_api::wire::Server {
                id: Some("00000000-0000-4000-8000-000000000000".into()),
                public: Some(true),
                icon_blob: Some("aWNvbg==".into()),
                icon_format: Some("png".into()),
                ..Default::default()
            })
            .await;
        let client = f.client().handle();
        let server = client
            .add_server(&f.server().base_url(), UnixMicros(0))
            .await?
            .id;
        let auth = client.auth(server)?;
        register(&auth, "staging-a").await?;
        let a = login(&auth, "staging-a").await?;
        register(&auth, "staging-b").await?;
        let b = login(&auth, "staging-b").await?;
        fixture::online(&a).await?;
        fixture::online(&b).await?;
        let history = a.history(seed().channel_id.parse()?).await?;
        history
            .page(HistoryQuery {
                limit: Some(100),
                ..Default::default()
            })
            .await?;
        let before = history.subscribe().await?.snapshot;
        assert!(!before.messages.is_empty());
        a.media().fetch(papo_sdk::MediaSource::ServerIcon).await?;
        let mut live = Vec::new();
        for (session, pattern) in [(&a, 1), (&b, 2), (&a, 3), (&b, 4)] {
            let rng = proptest::test_runner::TestRng::from_seed(
                proptest::test_runner::RngAlgorithm::ChaCha,
                &[pattern; 32],
            );
            live.push(
                session
                    .outgoing()
                    .stage_attachment(Incompressible(rng).take(SOURCE))
                    .await?,
            );
        }
        let report = client.trim_disk().await?;
        assert_eq!(
            (report.media_evictions, report.history_turns),
            (0, 0),
            "{report:?}"
        );
        assert!(!report.pressure, "{report:?}");
        assert!(report.outgoing_bytes >= SOURCE * 4);
        let after = history.subscribe().await?.snapshot;
        assert!(
            before
                .messages
                .iter()
                .map(|m| &m.id)
                .eq(after.messages.iter().map(|m| &m.id))
        );
        assert_eq!(before.gaps.len(), after.gaps.len());
        assert_eq!(
            &*a.media()
                .cached(papo_sdk::MediaSource::ServerIcon)
                .await?
                .value
                .bytes,
            b"icon"
        );
        drop(live);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
