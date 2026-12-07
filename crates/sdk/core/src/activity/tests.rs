//! Pure monotonic activity transitions use an injected paused Tokio clock; no sockets or wall clock.
use super::*;
use papo_api::gateway::{PresenceMember, PresenceSyncEvent, PresenceUpdateEvent, TypingEvent};
fn event(typing: bool) -> Event {
    Event::Known(KnownEvent::Typing(Box::new(TypingEvent {
        channel_id: Uuid::from_u128(1).to_string(),
        user_id: Uuid::from_u128(2).to_string(),
        is_typing: typing,
    })))
}
#[tokio::test(start_paused = true)]
async fn typing_expires_at_ten_seconds_and_refresh_and_stop_are_exact() {
    let now = Instant::now();
    let mut state = ActivitySnapshot::empty(Generation(1));
    assert!(state.apply(&event(true), now));
    assert!(!state.expire(now + Duration::from_secs(9)));
    state.apply(&event(true), now + Duration::from_secs(9));
    assert!(!state.expire(now + Duration::from_secs(10)));
    assert!(state.expire(now + Duration::from_secs(19)));
    assert!(state.typing.is_empty());
    state.apply(&event(true), now);
    state.apply(&event(false), now);
    assert!(state.typing.is_empty());
}
#[tokio::test(start_paused = true)]
async fn presence_is_complete_only_once_this_connections_sync_arrived() {
    let now = Instant::now();
    let mut state = ActivitySnapshot::empty(Generation(1));
    state.apply(
        &Event::Known(KnownEvent::PresenceUpdate(Box::new(PresenceUpdateEvent {
            user_id: Uuid::from_u128(2).to_string(),
            status: "online".into(),
            ..PresenceUpdateEvent::default()
        }))),
        now,
    );
    assert!(
        !state.presence_synced,
        "an update alone says nothing about the others"
    );
    state.apply(
        &Event::Known(KnownEvent::PresenceSync(Box::new(PresenceSyncEvent {
            members: vec![PresenceMember {
                user_id: Uuid::from_u128(3).to_string(),
                status: "busy".into(),
                ..PresenceMember::default()
            }],
        }))),
        now,
    );
    assert!(state.presence_synced);
    assert_eq!(
        state.presence.keys().copied().collect::<Vec<_>>(),
        [Uuid::from_u128(3)]
    );
    assert!(
        !ActivitySnapshot::empty(Generation(2)).presence_synced,
        "a new connection waits for its own sync"
    );
}
#[tokio::test(start_paused = true)]
async fn offline_presence_retires_typing_and_entry_capacity_is_bounded() {
    let now = Instant::now();
    let mut state = ActivitySnapshot::empty(Generation(1));
    state.apply(&event(true), now);
    state.apply(
        &Event::Known(KnownEvent::PresenceUpdate(Box::new(PresenceUpdateEvent {
            user_id: Uuid::from_u128(2).to_string(),
            status: "offline".into(),
            ..PresenceUpdateEvent::default()
        }))),
        now,
    );
    assert!(state.typing.is_empty());
    for user in 1..=1025 {
        state.apply(
            &Event::Known(KnownEvent::Typing(Box::new(TypingEvent {
                channel_id: Uuid::from_u128(1).to_string(),
                user_id: Uuid::from_u128(user).to_string(),
                is_typing: true,
            }))),
            now,
        );
    }
    assert_eq!(state.typing.len(), 1024);
    assert!(state.expire(now + Duration::from_secs(10)));
    assert!(state.typing.is_empty());
}

fn session() -> Arc<SessionInner> {
    use crate::{
        AccountId, AuthState, ServerAddress,
        secret::{CredentialGeneration, SecretKey},
    };
    use std::sync::atomic::AtomicU64;
    use tokio_util::sync::CancellationToken;
    let address = ServerAddress::parse("https://example.invalid").unwrap();
    let account = AccountId::new(address.id(), Uuid::from_u128(1));
    SessionInner::new(
        account,
        address,
        SecretKey::new(account, CredentialGeneration::new(1)),
        Arc::new(AtomicU64::new(1)),
        CancellationToken::new(),
        AuthState::Ready,
    )
}

#[tokio::test(start_paused = true)]
async fn expiry_worker_publishes_without_new_gateway_events_and_revocation_closes() {
    let session = session();
    let worker = tokio::spawn(expire_loop(session.clone()));
    let mut source = session.activity.subscribe();
    receive(&session, session.epochs.current().generation, &event(true));
    assert_eq!(source.borrow_and_update().typing.len(), 1);
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_secs(9)).await;
    assert!(!source.borrow().typing.is_empty());
    tokio::time::advance(Duration::from_secs(1)).await;
    source.changed().await.unwrap();
    assert!(source.borrow_and_update().typing.is_empty());
    session.stop().await;
    worker.await.unwrap();
    source.borrow_and_update();
    assert!(source.changed().await.is_err());
}

#[tokio::test(start_paused = true)]
async fn connection_loss_clears_live_state_and_old_generation_cannot_resurrect_it() {
    let session = session();
    let old = session.epochs.current().generation;
    receive(&session, old, &event(true));
    receive(
        &session,
        old,
        &Event::Known(KnownEvent::PresenceUpdate(Box::new(PresenceUpdateEvent {
            user_id: Uuid::from_u128(2).to_string(),
            status: "online".into(),
            ..PresenceUpdateEvent::default()
        }))),
    );
    assert_eq!(session.activity.borrow().presence.len(), 1);
    let next = session.epochs.advance().unwrap().generation;
    session
        .status(
            next,
            ConnectionState::Backoff {
                retry_at: Instant::now() + Duration::from_secs(1),
            },
        )
        .unwrap();
    receive(&session, old, &event(true));
    assert!(session.activity.borrow().typing.is_empty());
    assert!(session.activity.borrow().presence.is_empty());
    assert_eq!(session.activity.borrow().generation, next);
    receive(&session, next, &event(true));
    assert_eq!(session.activity.borrow().typing.len(), 1);
    session.status(next, ConnectionState::Offline).unwrap();
    assert!(session.activity.borrow().typing.is_empty());
    session.stop().await;
}

#[test]
fn typing_shares_presence_and_an_update_cannot_modify_a_retained_snapshot() {
    let mut current = ActivitySnapshot::empty(Generation(1));
    let user = Uuid::from_u128(2);
    let update = |status: &str| {
        Event::Known(KnownEvent::PresenceUpdate(Box::new(PresenceUpdateEvent {
            user_id: user.to_string(),
            status: status.to_owned(),
            ..PresenceUpdateEvent::default()
        })))
    };
    let now = Instant::now();
    current.apply(&update("online"), now);
    let old = current.clone();
    current.apply(&event(true), now);
    assert!(old.presence.ptr_eq(&current.presence));
    assert!(old.typing.is_empty());
    current.apply(&update("away"), now);
    assert_eq!(old.presence[&user].status, PresenceStatus::Online);
    assert_eq!(current.presence[&user].status, PresenceStatus::Away);
}

mod workload {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tests/fixtures/roster/workload.rs"
    ));
}

fn measure_activity(typing: bool) {
    let mut base = ActivitySnapshot::empty(Generation(1));
    base.presence_synced = true;
    base.presence = (1..=workload::size())
        .map(|n| {
            let user = Uuid::from_u128(n as u128);
            (
                user,
                Presence {
                    user,
                    status: PresenceStatus::Online,
                    status_message: Some(format!("status {n}")),
                    typing_phrase: None,
                },
            )
        })
        .collect();
    let state = StateCell::new(base);
    let mut view = state.subscribe();
    // Keep the previous version as a real UI projection does across a source change.
    let mut last = view.borrow_and_update().clone();
    workload::measure(|tick| {
        let event = if typing {
            event(tick % 2 == 0)
        } else {
            Event::Known(KnownEvent::PresenceUpdate(Box::new(PresenceUpdateEvent {
                user_id: Uuid::from_u128(2).to_string(),
                status: if tick % 2 == 0 { "busy" } else { "online" }.into(),
                ..PresenceUpdateEvent::default()
            })))
        };
        state.send_if_modified(|snapshot| snapshot.apply(&event, Instant::now()));
        let next = view.borrow_and_update().clone();
        std::hint::black_box(&last);
        last = next;
    });
}

#[test]
#[ignore = "large-roster workload"]
fn scaling_presence_snapshot() {
    measure_activity(false);
}

#[test]
#[ignore = "large-roster workload"]
fn scaling_typing_snapshot() {
    measure_activity(true);
}
