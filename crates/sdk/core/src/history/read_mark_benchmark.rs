//! End-to-end maintenance cost while the live server mark is outside the resident history.

use super::{benchmark_fixture, cache_fixture as fixture};
use crate::{ReadState, ServerReadPoint, UnreadCount};
use papo_api::Uuid;
use std::{sync::Arc, time::Instant};

#[test]
#[ignore = "release measurement with 200, 10k and 100k resident messages"]
fn repeated_unresolved_read_mark_maintenance() {
    const SAMPLES: usize = 51;
    for size in [200, 10_000, 100_000] {
        let directory = tempfile::tempdir().unwrap();
        let (mut client, session) = crate::notifications::tests::fixture(directory.path());
        client
            .block_on(async {
                let channel = Uuid::from_u128(fixture::CHANNEL);
                benchmark_fixture::publish(&session, channel, size, |_, _| {}).await;
                let reading = &session.inner.reading;
                reading.image.send_if_modified(|current| {
                    Arc::make_mut(current)
                        .channels
                        .insert(channel, ReadState::default());
                    true
                });
                reading.unresolved.lock().await.insert(
                    channel,
                    ServerReadPoint {
                        message_id: Uuid::from_u128(size + 1),
                        recorded_at: None,
                    },
                );
                // Equalize the amount of history in each sample. Warm the complete task
                // first, then measure the local refresh work without the interval's sleep.
                let batch = (200_000 / size).max(2);
                for _ in 0..5 {
                    crate::reading::reconcile::refresh(&session).await.unwrap();
                }
                let mut elapsed = Vec::with_capacity(SAMPLES);
                let cpu_start = benchmark_fixture::scheduled_ns();
                for _ in 0..SAMPLES {
                    let started = Instant::now();
                    for _ in 0..batch {
                        crate::reading::reconcile::refresh(&session).await.unwrap();
                    }
                    elapsed.push(started.elapsed().as_nanos() / batch);
                }
                let cpu = cpu_start
                    .zip(benchmark_fixture::scheduled_ns())
                    .map(|(start, end)| (end - start) / (batch * SAMPLES as u128));
                assert!(reading.unresolved.lock().await.contains_key(&channel));
                assert_eq!(
                    reading.image.borrow().channels[&channel].unread_count,
                    UnreadCount::AtLeast(0)
                );
                elapsed.sort_unstable();
                eprintln!(
                    "resident={size} n={SAMPLES} batch={batch} cpu_ns={cpu:?} p50_ns={} p95_ns={}",
                    elapsed[SAMPLES / 2],
                    elapsed[(SAMPLES * 95).div_ceil(100) - 1]
                );
            })
            .unwrap();
        client.shutdown().unwrap();
    }
}
