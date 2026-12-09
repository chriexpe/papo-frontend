//! Restart, replacement and observer retirement over one durable notification policy.

use super::*;
use crate::{NotificationError, notifications::expiry};

#[test]
fn failed_expiry_retirement_keeps_durable_facts_and_emits_no_success_signal() {
    let directory = tempfile::tempdir().unwrap();
    let clock = Clock::at(10);
    let (mut client, session) = fixture_with_config(directory.path(), clock.config());
    client
        .block_on(
            session
                .notifications()
                .set_channel_mute(CHANNEL, Some(ChannelMute::Until { expires_at_us: 100 })),
        )
        .unwrap()
        .unwrap();
    let connection = rusqlite::Connection::open(directory.path().join("state.sqlite")).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER reject_expiry BEFORE INSERT ON notification_state
         BEGIN SELECT RAISE(ABORT, 'injected expiry failure'); END",
        )
        .unwrap();
    let changes = session.inner.notifications.policy_changes.subscribe();
    clock.set(100);
    client
        .block_on(async {
            assert!(session.notifications().settings().await.is_err());
            assert_eq!(
                ledger::settings(&session).await.unwrap().muted[&CHANNEL],
                ChannelMute::Until { expires_at_us: 100 }
            );
            assert!(!changes.has_changed().unwrap());
        })
        .unwrap();
    // Before a successful FULL retirement, a backward clock still evaluates the stored deadline.
    clock.set(50);
    connection
        .execute_batch("DROP TRIGGER reject_expiry")
        .unwrap();
    client
        .block_on(async {
            assert!(
                session
                    .notifications()
                    .settings()
                    .await
                    .unwrap()
                    .is_muted(CHANNEL, UnixMicros(50))
            );
        })
        .unwrap();
    client.shutdown().unwrap();
}

#[test]
fn a_committed_extension_survives_the_old_deadline_and_can_be_replaced_or_removed() {
    let directory = tempfile::tempdir().unwrap();
    let clock = Clock::at(10);
    let (mut client, session) = fixture_with_config(directory.path(), clock.config());
    client
        .block_on(async {
            let service = session.notifications();
            service
                .set_channel_mute(CHANNEL, Some(ChannelMute::Until { expires_at_us: 100 }))
                .await
                .unwrap();
            service
                .set_channel_mute(CHANNEL, Some(ChannelMute::Until { expires_at_us: 200 }))
                .await
                .unwrap();
            clock.set(100);
            assert_eq!(
                service.settings().await.unwrap().muted[&CHANNEL],
                ChannelMute::Until { expires_at_us: 200 }
            );
            service
                .set_channel_mute(CHANNEL, Some(ChannelMute::Indefinite))
                .await
                .unwrap();
            clock.set(300);
            assert_eq!(
                service.settings().await.unwrap().muted[&CHANNEL],
                ChannelMute::Indefinite
            );
            service.set_channel_mute(CHANNEL, None).await.unwrap();
            assert!(service.settings().await.unwrap().muted.is_empty());
            service
                .set_channel_mute(CHANNEL, Some(ChannelMute::Until { expires_at_us: 300 }))
                .await
                .unwrap();
            assert!(service.settings().await.unwrap().muted.is_empty());
        })
        .unwrap();
    client.shutdown().unwrap();
}

#[test]
fn expiry_wakes_a_live_observer_and_full_retirement_prevents_clock_rollback_resurrection() {
    let directory = tempfile::tempdir().unwrap();
    let clock = Clock::at(10);
    let (mut client, session) = fixture_with_config(directory.path(), clock.config());
    client
        .block_on(async {
            let service = session.notifications();
            service
                .set_channel_mute(CHANNEL, Some(ChannelMute::Until { expires_at_us: 100 }))
                .await
                .unwrap();
            let mut observation = service.subscribe_settings();
            assert!(
                observation
                    .next()
                    .await
                    .unwrap()
                    .is_muted(CHANNEL, UnixMicros(10))
            );
            clock.set(100);
            while !observation.next().await.unwrap().muted.is_empty() {}
            assert!(ledger::settings(&session).await.unwrap().muted.is_empty());
            clock.set(50);
            assert!(service.settings().await.unwrap().muted.is_empty());
            session.inner.root.cancel();
            assert!(matches!(
                observation.next().await,
                Err(NotificationError::Session(
                    crate::ClientError::Closed
                ))
            ));
        })
        .unwrap();
    client.shutdown().unwrap();
}

#[test]
fn restart_before_and_after_expiry_preserves_only_effective_owned_policy() {
    let directory = tempfile::tempdir().unwrap();
    let clock = Clock::at(10);
    let (mut client, session) = fixture_with_config(directory.path(), clock.config());
    client
        .block_on(
            session
                .notifications()
                .set_channel_mute(CHANNEL, Some(ChannelMute::Until { expires_at_us: 100 })),
        )
        .unwrap()
        .unwrap();
    client.shutdown().unwrap();
    drop(session);
    drop(client);
    clock.set(50);
    let (mut client, session) = fixture_with_config(directory.path(), clock.config());
    client
        .block_on(async {
            assert!(
                session
                    .notifications()
                    .settings()
                    .await
                    .unwrap()
                    .is_muted(CHANNEL, UnixMicros(50))
            );
        })
        .unwrap();
    client.shutdown().unwrap();
    drop(session);
    drop(client);
    clock.set(150);
    let (mut client, session) = fixture_with_config(directory.path(), clock.config());
    client
        .block_on(async {
            // Cold producers evaluate the committed deadline even before a settings observer starts.
            let stored = ledger::settings(&session).await.unwrap();
            assert!(!stored.is_muted(CHANNEL, expiry::now(&session).unwrap()));
            assert!(
                session
                    .notifications()
                    .settings()
                    .await
                    .unwrap()
                    .muted
                    .is_empty()
            );
            clock.set(50);
            assert!(
                session
                    .notifications()
                    .settings()
                    .await
                    .unwrap()
                    .muted
                    .is_empty()
            );
        })
        .unwrap();
    client.shutdown().unwrap();
}

async fn second_account(first: &Session) -> Session {
    let client = &first.client;
    let address = crate::ServerAddress::parse("https://notification.invalid").unwrap();
    let account = crate::AccountId::new(address.id(), Uuid::from_u128(9));
    let credential = client
        .inner
        .registry
        .add_account(account, "second".into(), None, None, false, UnixMicros(0))
        .await
        .unwrap();
    let inner = crate::session::SessionInner::new(
        account,
        address,
        crate::secret::SecretKey::new(account, credential),
        Arc::clone(&client.inner.pool.next),
        client.inner.pool.root.child_token(),
        crate::AuthState::Ready,
    );
    client.inner.pool.insert(Arc::clone(&inner)).await;
    Session {
        inner,
        client: client.clone(),
    }
}

#[test]
fn identical_channel_ids_in_another_account_keep_independent_mutes_and_revoke_exact_owners() {
    let directory = tempfile::tempdir().unwrap();
    let clock = Clock::at(10);
    let (mut client, first) = fixture_with_config(directory.path(), clock.config());
    client
        .block_on(async {
            let second = second_account(&first).await;
            first
                .notifications()
                .set_channel_mute(CHANNEL, Some(ChannelMute::Until { expires_at_us: 100 }))
                .await
                .unwrap();
            second
                .notifications()
                .set_channel_mute(CHANNEL, Some(ChannelMute::Indefinite))
                .await
                .unwrap();
            clock.set(100);
            assert!(
                first
                    .notifications()
                    .settings()
                    .await
                    .unwrap()
                    .muted
                    .is_empty()
            );
            assert_eq!(
                second.notifications().settings().await.unwrap().muted[&CHANNEL],
                ChannelMute::Indefinite
            );
            first.inner.root.cancel();
            assert!(
                first
                    .notifications()
                    .set_channel_mute(CHANNEL, None)
                    .await
                    .is_err()
            );
            assert_eq!(
                second.notifications().settings().await.unwrap().muted[&CHANNEL],
                ChannelMute::Indefinite
            );
        })
        .unwrap();
    client.shutdown().unwrap();
}
