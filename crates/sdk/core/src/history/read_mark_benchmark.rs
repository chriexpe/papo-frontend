//! End-to-end maintenance cost while the live server mark is outside the resident history.

use std::{sync::Arc, time::Instant};

use papo_api::{HistoryOrder, Uuid};

use super::{cache_fixture as fixture, model::Entry, ordering::Point};
use crate::{ReadState, ServerReadPoint, UnreadCount};

/// Populate the same ordered model and payload publication as a paged conversation.
/// Building the middle entries directly keeps large-fixture setup outside the measured path.
async fn populate(session: &crate::Session, size: u128) -> Arc<super::channel::Channel> {
    let channel = session
        .inner
        .history
        .channel(Uuid::from_u128(fixture::CHANNEL))
        .await;
    let generation = session.generation();
    let mut state = channel.state.lock().await;
    fixture::merge(
        &mut state.model,
        &[fixture::message(size), fixture::message(1)],
        None,
        HistoryOrder::Desc,
        false,
        generation.get(),
    );
    let revision = state.model.revision;
    for id in 2..size {
        let message = fixture::message(id);
        let point = Point::from(&message.cursor().unwrap());
        let key = point.key().unwrap();
        let mut entry = Entry::empty(revision);
        entry.point = Some(point);
        entry.message = Some(message);
        entry.timeline = true;
        entry.validated_generation = generation.get();
        state.model.entries.insert(key.id_bytes(), entry);
        state.model.order.insert(key, key.id_bytes());
    }
    channel.publish(&state, generation).unwrap();
    assert_eq!(
        u128::try_from(channel.subscribe().unwrap().snapshot.messages.len()).unwrap(),
        size
    );
    drop(state);
    channel
}

#[test]
#[ignore = "release measurement with 200, 10k and 100k resident messages"]
fn repeated_unresolved_read_mark_maintenance() {
    const SAMPLES: usize = 51;
    for size in [200, 10_000, 100_000] {
        let directory = tempfile::tempdir().unwrap();
        let (mut client, session) = crate::notifications::tests::fixture(directory.path());
        client
            .block_on(async {
                let channel = populate(&session, size).await;
                let reading = &session.inner.reading;
                reading.image.send_if_modified(|current| {
                    Arc::make_mut(current)
                        .channels
                        .insert(channel.id, ReadState::default());
                    true
                });
                reading.unresolved.lock().await.insert(
                    channel.id,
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
                let cpu_start = scheduled_ns();
                for _ in 0..SAMPLES {
                    let started = Instant::now();
                    for _ in 0..batch {
                        crate::reading::reconcile::refresh(&session).await.unwrap();
                    }
                    elapsed.push(started.elapsed().as_nanos() / batch);
                }
                let cpu = cpu_start
                    .zip(scheduled_ns())
                    .map(|(start, end)| (end - start) / (batch * SAMPLES as u128));
                assert!(reading.unresolved.lock().await.contains_key(&channel.id));
                assert_eq!(
                    reading.image.borrow().channels[&channel.id].unread_count,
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

/// Linux scheduler CPU nanoseconds of the test thread driving `Client::block_on`.
/// A brief sleep flushes its last time slice before reading the counter.
fn scheduled_ns() -> Option<u128> {
    std::thread::sleep(std::time::Duration::from_millis(1));
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}
