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
            .replace_contradicted(
                &cache,
                *Uuid::from_u128(CHANNEL).as_bytes(),
                Generation(1),
                revision,
                &points,
            )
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

/// A live event for the test channel.
fn deletion(id: u128) -> papo_api::gateway::KnownEvent {
    papo_api::gateway::KnownEvent::MessageDelete(Box::new(papo_api::gateway::MessageDeleteEvent {
        id: Uuid::from_u128(id).to_string(),
        channel_id: Uuid::from_u128(CHANNEL).to_string(),
    }))
}

fn arrival(id: u128, offset: i64) -> papo_api::gateway::KnownEvent {
    let message = message_at(u128::try_from(offset).unwrap(), id, false);
    papo_api::gateway::KnownEvent::Message(Box::new(papo_api::gateway::MessageEvent {
        id: Uuid::from_u128(id).to_string(),
        channel_id: Uuid::from_u128(CHANNEL).to_string(),
        author_id: Uuid::from_u128(9).to_string(),
        content: "live".into(),
        created_at: message.created_at.unwrap(),
        reply_to: None,
        webhook_id: None,
        external_author: None,
        attachments: Vec::new(),
    }))
}

#[test]
fn what_arrived_during_the_request_survives_the_replacement_and_a_reopen() {
    let fixture = Fixture::new();
    fixture.runtime().block_on(async {
        let cache = cache(&fixture, &[CHANNEL]).await;
        let mut state = open(&cache, CHANNEL, 1).await;
        state
            .model
            .merge_page(&ticket(state.model.revision), &page(0), false)
            .unwrap();
        persist(&mut state, &cache, 1).await;

        // The request starts here; while it is out the channel deletes message 3 and gets 9.
        let request = ticket(state.model.revision);
        state.model.event(&deletion(3), 1).unwrap();
        state.model.event(&arrival(9, 50), 1).unwrap();

        // The server's page: the same ids at other times, still holding message 3.
        let served = page(100);
        let points = request.validate(&served, false).unwrap();
        assert!(state.model.contradicts(&points).unwrap());
        state
            .replace_contradicted(
                &cache,
                *Uuid::from_u128(CHANNEL).as_bytes(),
                Generation(1),
                request.revision,
                &points,
            )
            .await
            .unwrap();
        state.model.merge_page(&request, &served, false).unwrap();
        state
            .persist(&cache, *Uuid::from_u128(CHANNEL).as_bytes(), &epoch(1))
            .await
            .unwrap();

        let shown = |state: &super::persistence::State| {
            state
                .model
                .order
                .values()
                .map(|id| u128::from_be_bytes(*id))
                .collect::<Vec<_>>()
        };
        let live = shown(&state);
        assert!(!live.contains(&3), "the deletion stands");
        assert!(live.contains(&9), "the arrival stands");
        assert_eq!(live.len(), 5, "1, 2, 4, 5 from the page and 9");
        let reopened = open(&cache, CHANNEL, 1).await;
        assert_eq!(shown(&reopened), live);
    });
}

fn edit(id: u128, content: &str) -> papo_api::gateway::KnownEvent {
    papo_api::gateway::KnownEvent::MessageEdit(Box::new(papo_api::gateway::MessageEditEvent {
        id: Uuid::from_u128(id).to_string(),
        channel_id: Uuid::from_u128(CHANNEL).to_string(),
        content: content.into(),
        edited_at: "2027-01-01T00:00:00.000000Z".into(),
    }))
}

fn embeds(id: u128) -> papo_api::gateway::KnownEvent {
    papo_api::gateway::KnownEvent::MessageEmbedsUpdate(Box::new(
        papo_api::gateway::MessageEmbedsUpdateEvent {
            channel_id: Uuid::from_u128(CHANNEL).to_string(),
            message_id: Uuid::from_u128(id).to_string(),
            embeds: vec![papo_api::wire::Embed {
                title: Some("kept".into()),
                ..papo_api::wire::Embed::default()
            }],
        },
    ))
}

/// Replaces the cache with `served` and merges it, after `during` ran on the old model: the
/// changes the channel accepted while the request was out. The result is persisted; the state
/// returned is the live one, with its cache to reopen.
async fn replaced_after(
    fixture: &Fixture,
    during: impl FnOnce(&mut super::model::Model),
    served: Vec<Message>,
) -> (
    super::persistence::State,
    Vec<Point>,
    std::sync::Arc<crate::AccountCache>,
) {
    let cache = cache(fixture, &[CHANNEL]).await;
    let mut state = open(&cache, CHANNEL, 1).await;
    state
        .model
        .merge_page(&ticket(state.model.revision), &page(0), false)
        .unwrap();
    persist(&mut state, &cache, 1).await;
    let request = ticket(state.model.revision);
    during(&mut state.model);
    let points = request.validate(&served, false).unwrap();
    state
        .settle_contradiction(
            &cache,
            &points,
            *Uuid::from_u128(CHANNEL).as_bytes(),
            Generation(1),
            request.revision,
        )
        .await
        .unwrap();
    state.model.merge_page(&request, &served, false).unwrap();
    state
        .persist(&cache, *Uuid::from_u128(CHANNEL).as_bytes(), &epoch(1))
        .await
        .unwrap();
    (state, points, cache)
}

fn content(state: &super::persistence::State, id: u128) -> Option<String> {
    state
        .model
        .entries
        .get(Uuid::from_u128(id).as_bytes())?
        .message
        .as_ref()?
        .content
        .clone()
}

#[test]
fn an_edit_of_the_contradicted_row_keeps_its_text_at_the_servers_position() {
    let fixture = Fixture::new();
    fixture.runtime().block_on(async {
        let (_, points, cache) = replaced_after(
            &fixture,
            |model| {
                model.event(&edit(3, "edited"), 1).unwrap();
            },
            page(100),
        )
        .await;
        let state = open(&cache, CHANNEL, 1).await;
        assert_eq!(content(&state, 3).as_deref(), Some("edited"));
        let position = state
            .model
            .entries
            .get(Uuid::from_u128(3).as_bytes())
            .and_then(|entry| entry.point.as_ref())
            .map(|point| point.key().unwrap());
        let served = points
            .iter()
            .map(|point| point.key().unwrap())
            .find(|key| key.id_bytes() == *Uuid::from_u128(3).as_bytes());
        assert_eq!(position, served, "the page decides where it lies");
    });
}

#[test]
fn an_edit_held_for_an_unloaded_row_and_a_newer_embed_update_survive_the_replacement() {
    let fixture = Fixture::new();
    fixture.runtime().block_on(async {
        // Message 8 is only in the page; 2 is cached and gets a newer embed update.
        let mut served = page(100);
        served.insert(0, message_at(100 + 8, 8, false));
        let (_, _, cache) = replaced_after(
            &fixture,
            |model| {
                model.event(&edit(8, "held edit"), 1).unwrap();
                model.event(&embeds(2), 1).unwrap();
            },
            served,
        )
        .await;
        let state = open(&cache, CHANNEL, 1).await;
        assert_eq!(content(&state, 8).as_deref(), Some("held edit"));
        let embedded = state
            .model
            .entries
            .get(Uuid::from_u128(2).as_bytes())
            .and_then(|entry| entry.message.as_ref())
            .and_then(|message| message.embeds.as_ref())
            .and_then(|embeds| embeds.first())
            .and_then(|embed| embed.title.clone());
        assert_eq!(embedded.as_deref(), Some("kept"));
    });
}

#[test]
fn a_pin_loaded_during_the_request_is_promoted_by_its_creation_after_the_replacement() {
    let fixture = Fixture::new();
    fixture.runtime().block_on(async {
        // Message 9 is read by the pins request before its creation arrives; the page lacks it.
        let pinned = message_at(50, 9, false);
        let (mut state, _, cache) = replaced_after(
            &fixture,
            |model| {
                let pins = ticket(model.revision);
                model.pins(&pins, std::slice::from_ref(&pinned)).unwrap();
            },
            page(100),
        )
        .await;
        state.model.event(&arrival(9, 50), 1).unwrap();
        state
            .persist(&cache, *Uuid::from_u128(CHANNEL).as_bytes(), &epoch(1))
            .await
            .unwrap();
        let reopened = open(&cache, CHANNEL, 1).await;
        assert!(
            reopened
                .model
                .order
                .values()
                .any(|id| *id == *Uuid::from_u128(9).as_bytes()),
            "the promoted pin is a timeline row after a reopen"
        );
    });
}
