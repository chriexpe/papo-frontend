//! A server page the cached history contradicts (a message the cache holds, at another
//! position: a server restored or reset) replaces the channel's cached set instead of
//! refusing every later page. Uses the real account-cache SQLite.

use papo_api::{HistoryOrder, Uuid, wire::Message};

use super::{
    HistoryError,
    cache_fixture::{CHANNEL, cache, epoch, message_at, open, persist},
    merge::Ticket,
    ordering::Point,
};
use crate::{Generation, storage_tests::Fixture};

/// Messages 1..=5, the newest first, `shift` µs later than the cached run's.
fn page(shift: u128) -> Vec<Message> {
    (1..=5)
        .rev()
        .map(|id| message_at(id + shift, id, false))
        .collect()
}

fn ticket(revision: u64) -> Ticket {
    Ticket {
        channel: *Uuid::from_u128(CHANNEL).as_bytes(),
        generation: 1,
        revision,
        cursor: None,
        order: HistoryOrder::Desc,
        limit: 100,
    }
}

#[test]
fn a_contradicted_cache_is_replaced_and_the_page_is_kept() {
    let fixture = Fixture::new();
    fixture.runtime().block_on(async {
        let cache = cache(&fixture, &[CHANNEL]).await;
        let mut state = open(&cache, CHANNEL, 1).await;
        let cached = page(0);
        state
            .model
            .merge_page(&ticket(state.model.revision), &cached, false)
            .unwrap();
        persist(&mut state, &cache, 1).await;
        let old_set = state.set_id;
        let revision = state.model.revision;

        // The same ids, each at another time: valid by itself, contradicting the cache.
        let served = page(100);
        let served_ticket = ticket(revision);
        let points = served_ticket.validate(&served, false).unwrap();
        assert!(state.model.contradicts(&points).unwrap());
        assert!(matches!(
            state.model.merge_page(&served_ticket, &served, false),
            Err(HistoryError::InvalidPage)
        ));

        state
            .replace_contradicted(&cache, *Uuid::from_u128(CHANNEL).as_bytes(), Generation(1))
            .await
            .unwrap();
        assert_ne!(state.set_id, old_set);
        assert!(state.model.entries.is_empty());
        assert_eq!(state.model.revision, revision);
        state
            .model
            .merge_page(&served_ticket, &served, false)
            .unwrap();
        assert!(state.model.revision > revision);
        state
            .persist(&cache, *Uuid::from_u128(CHANNEL).as_bytes(), &epoch(1))
            .await
            .unwrap();

        // A new process reads the server's version.
        let reloaded = open(&cache, CHANNEL, 1).await;
        let expected: Vec<Point> = points.into_iter().rev().collect();
        let keys: Vec<_> = reloaded.model.order.keys().copied().collect();
        assert_eq!(
            keys,
            expected
                .iter()
                .map(|point| point.key().unwrap())
                .collect::<Vec<_>>()
        );
    });
}
