//! Normal accepted history publications shared by release workloads.

use std::sync::Arc;

use super::{HistorySnapshot, cache_fixture, merge::Ticket, model::Entry, ordering::Point};
use crate::{HistoryOrder, Message, Session, Uuid};

pub(crate) async fn publish(
    session: &Session,
    channel_id: Uuid,
    size: u128,
    decorate: impl Fn(u128, &mut Message),
) -> Arc<HistorySnapshot> {
    let channel = session.inner.history.channel(channel_id).await;
    let generation = session.generation();
    let mut state = channel.state.lock().await;
    let message = |index| {
        let mut message = cache_fixture::message(index);
        message.channel_id = Some(channel_id.to_string());
        decorate(index, &mut message);
        message
    };
    let ticket = Ticket {
        channel: *channel_id.as_bytes(),
        generation: generation.get(),
        revision: state.model.revision,
        cursor: None,
        order: HistoryOrder::Desc,
        limit: 100,
    };
    state
        .model
        .merge_page(&ticket, &[message(size), message(1)], false)
        .unwrap();
    let revision = state.model.revision;
    for id in 2..size {
        let message = message(id);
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
    let snapshot = channel.subscribe().unwrap().snapshot;
    assert_eq!(snapshot.messages.len() as u128, size);
    snapshot
}

/// Linux scheduler CPU nanoseconds of the test thread driving `Client::block_on`.
/// A brief sleep flushes its last time slice before reading the counter.
pub(crate) fn scheduled_ns() -> Option<u128> {
    std::thread::sleep(std::time::Duration::from_millis(1));
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}
