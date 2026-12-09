//! Per-channel recount including the SQLite read evidence and historical reply classification.

use std::time::Instant;

use super::*;
use crate::{MessageKey, NotificationSettings, history::benchmark_fixture};

#[test]
#[ignore = "release measurement of recent, broad and parent-dense unread intervals"]
fn unread_reply_parent_cost() {
    for size in [200_u128, 10_000, 100_000] {
        for (label, unread, parents, reply_every) in [
            ("mixed", 100.min(size / 2), 4, 8),
            ("recent", 100.min(size / 2), 4, 1),
            ("few", size / 2, 4, 1),
            ("many", size / 2, size / 2, 1),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let (mut client, session) = crate::notifications::tests::fixture(directory.path());
            client
                .block_on(measure(&session, size, label, unread, parents, reply_every))
                .unwrap();
            client.shutdown().unwrap();
        }
    }
}

async fn measure(
    session: &Session,
    size: u128,
    label: &str,
    unread: u128,
    parents: u128,
    reply_every: u128,
) {
    const SAMPLES: usize = 31;
    let channel = Uuid::from_u128(2);
    let account = session.account().user();
    let boundary = size - unread;
    let snapshot = benchmark_fixture::publish(session, channel, size, |id, message| {
        let author = if id <= boundary {
            account
        } else {
            Uuid::from_u128(9)
        };
        message.author_id = Some(author.to_string());
        message.content = Some("reply count fixture".into());
        if id > boundary && (id - boundary - 1).is_multiple_of(reply_every) {
            // Mixed conversations reply to recent held parents. The all-reply
            // stress intervals also exercise replies reaching the oldest rows.
            let offset = if reply_every == 1 {
                0
            } else {
                boundary - parents
            };
            let parent = offset + ((id - boundary - 1) / reply_every) % parents + 1;
            message.reply_to = Some(Uuid::from_u128(parent).to_string());
        }
    })
    .await;
    let boundary_index = usize::try_from(boundary - 1).unwrap();
    let point = MessageKey::from_message(&snapshot.messages[boundary_index]).unwrap();
    let expected = UnreadCount::Exact(unread.div_ceil(reply_every).try_into().unwrap());
    let state = ReadState {
        local_point: Some(point),
        unread_count: UnreadCount::Exact(unread.try_into().unwrap()),
        ..ReadState::default()
    };
    session.inner.reading.image.send_if_modified(|image| {
        let image = Arc::make_mut(image);
        image.generation = session.generation();
        image.channels.insert(channel, state.clone());
        true
    });
    let input = Input {
        history: Some((snapshot.generation, snapshot.version)),
        reading: Some(state),
        boundary: ChannelBoundary::default(),
        gate: ChannelGate::Proceed,
        policy: ChannelPolicy::new(
            &NotificationSettings::default(),
            &papo_api::wire::Notifications::default(),
            channel,
            false,
            Some(&crate::BackendMode::All),
            crate::UnixMicros(0),
        ),
        alternative_policy: None,
        backend_ready: true,
        direct_message: false,
    };
    let run = || {
        evaluate(
            session,
            channel,
            session.generation(),
            &input,
            Some(&snapshot),
        )
    };
    for _ in 0..3 {
        assert_eq!(run().await.mention_count, expected);
    }
    let mut elapsed = Vec::with_capacity(SAMPLES);
    let cpu_start = benchmark_fixture::scheduled_ns();
    for _ in 0..SAMPLES {
        let start = Instant::now();
        let counted = run().await;
        elapsed.push(start.elapsed().as_nanos());
        assert_eq!(counted.mention_count, expected);
    }
    let cpu = cpu_start
        .zip(benchmark_fixture::scheduled_ns())
        .map(|(start, end)| (end - start) / SAMPLES as u128);
    elapsed.sort_unstable();
    eprintln!(
        "rows={size} workload={label} unread={unread} parents={parents} cpu_ns={cpu:?} p50_ns={} p95_ns={}",
        elapsed[SAMPLES / 2],
        elapsed[(SAMPLES * 95).div_ceil(100) - 1]
    );
}
