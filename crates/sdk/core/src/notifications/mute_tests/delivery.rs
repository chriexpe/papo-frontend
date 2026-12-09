//! Background delivery and badge expiry use committed settings without a foreground timer dependency.

use super::*;

#[test]
fn background_policy_expiry_allows_new_candidates_but_never_replays_claimed_suppression() {
    let directory = tempfile::tempdir().unwrap();
    let clock = Clock::at(10);
    let (mut client, session) = fixture_with_config(directory.path(), clock.config());
    client
        .block_on(async {
            // Seed the existing durable owner without starting a foreground expiry worker.
            let mut settings = NotificationSettings::default();
            settings
                .muted
                .insert(CHANNEL, ChannelMute::Until { expires_at_us: 100 });
            ledger::save_settings(&session, settings).await.unwrap();
            let resources = PolicyResources::channels_and_dms(
                session.generation(),
                session
                    .inner
                    .resources
                    .borrow()
                    .channels
                    .iter()
                    .cloned()
                    .collect(),
                Vec::new(),
            );
            assert!(matches!(
                deliver::deliver_with_resources(
                    &session,
                    session.generation(),
                    candidate(),
                    &resources
                )
                .await
                .unwrap(),
                DeliveryOutcome::Handled(None)
            ));
            clock.set(100);
            assert!(matches!(
                deliver::deliver_with_resources(
                    &session,
                    session.generation(),
                    candidate(),
                    &resources
                )
                .await
                .unwrap(),
                DeliveryOutcome::Handled(None)
            ));
            let mut fresh = candidate();
            fresh.message = Uuid::from_u128(8);
            assert!(matches!(
                deliver::deliver_with_resources(&session, session.generation(), fresh, &resources)
                    .await
                    .unwrap(),
                DeliveryOutcome::Handled(Some(_))
            ));
        })
        .unwrap();
    client.shutdown().unwrap();
}

#[test]
fn a_badge_subscriber_alone_recounts_when_the_committed_mute_expires() {
    let directory = tempfile::tempdir().unwrap();
    let clock = Clock::at(10);
    let (mut client, session) = fixture_with_config(directory.path(), clock.config());
    client
        .block_on(async {
            let mut settings = NotificationSettings::default();
            settings
                .muted
                .insert(CHANNEL, ChannelMute::Until { expires_at_us: 100 });
            ledger::save_settings(&session, settings).await.unwrap();
            let mut badges = session.subscribe_badges();
            loop {
                if badges
                    .borrow_and_update()
                    .channels
                    .get(&CHANNEL)
                    .is_some_and(|row| row.mention_count == crate::UnreadCount::Exact(0))
                {
                    break;
                }
                badges.changed().await.unwrap();
            }
            clock.set(100);
            loop {
                if badges
                    .borrow_and_update()
                    .channels
                    .get(&CHANNEL)
                    .is_some_and(|row| row.mention_count == crate::UnreadCount::AtLeast(0))
                {
                    break;
                }
                badges.changed().await.unwrap();
            }
        })
        .unwrap();
    client.shutdown().unwrap();
}

#[test]
fn failed_retirement_recounts_badges_but_cannot_deliver_without_a_durable_claim() {
    let directory = tempfile::tempdir().unwrap();
    let clock = Clock::at(10);
    let (mut client, session) = fixture_with_config(directory.path(), clock.config());
    let mut badges = client
        .block_on(async {
            let mut settings = NotificationSettings::default();
            settings
                .muted
                .insert(CHANNEL, ChannelMute::Until { expires_at_us: 100 });
            ledger::save_settings(&session, settings).await.unwrap();
            let mut badges = session.subscribe_badges();
            loop {
                if badges
                    .borrow_and_update()
                    .channels
                    .get(&CHANNEL)
                    .is_some_and(|row| row.mention_count == crate::UnreadCount::Exact(0))
                {
                    break;
                }
                badges.changed().await.unwrap();
            }
            badges
        })
        .unwrap();
    let connection = rusqlite::Connection::open(directory.path().join("state.sqlite")).unwrap();
    connection.execute_batch(
        "CREATE TRIGGER reject_expiry_retirement BEFORE UPDATE OF settings ON notification_state
         BEGIN SELECT RAISE(ABORT, 'injected expiry failure'); END",
    ).unwrap();
    let commits = session.inner.notifications.policy_changes.subscribe();
    clock.set(100);
    client
        .block_on(async {
            loop {
                if badges
                    .borrow_and_update()
                    .channels
                    .get(&CHANNEL)
                    .is_some_and(|row| row.mention_count == crate::UnreadCount::AtLeast(0))
                {
                    break;
                }
                badges.changed().await.unwrap();
            }
            assert!(
                !commits.has_changed().unwrap(),
                "time invalidation is not a successful policy write"
            );
            assert_elapsed_policy_with_failed_writer(&session).await;
            assert!(!commits.has_changed().unwrap());
        })
        .unwrap();
    client.shutdown().unwrap();
    drop(badges);
    drop(commits);
    drop(session);
    drop(client);
    connection
        .execute_batch("DROP TRIGGER reject_expiry_retirement")
        .unwrap();
    drop(connection);
    let (mut client, session) = fixture_with_config(directory.path(), clock.config());
    client
        .block_on(assert_delivery_recovers_after_reopen(&session))
        .unwrap();
    client.shutdown().unwrap();
}

async fn assert_elapsed_policy_with_failed_writer(session: &Session) {
    let settings = ledger::settings(session).await.unwrap();
    assert_eq!(
        settings.muted[&CHANNEL],
        ChannelMute::Until { expires_at_us: 100 }
    );
    let backend = papo_api::wire::Notifications::default();
    let policy = ChannelPolicy::new(
        &settings,
        &backend,
        CHANNEL,
        false,
        Some(&crate::BackendMode::OnlyMentions),
        crate::notifications::expiry::now(session).unwrap(),
    );
    assert_eq!(policy.delivery_eligible(true), Some(true));
    assert!(session.notifications().settings().await.is_err());
    let resources = PolicyResources::from_snapshot(&session.inner.resources.borrow());
    // A SQLite failure fences the FULL writer. Elapsed policy cannot bypass its ledger.
    assert!(matches!(
        deliver::deliver_with_resources(session, session.generation(), candidate(), &resources)
            .await,
        Err(crate::NotificationError::Session(
            crate::ClientError::Storage(crate::StorageError::Worker(
                crate::storage_worker::WorkerError::DatabaseClosed
            ))
        ))
    ));
    assert!(
        !ledger::is_claimed(session, session.generation(), candidate().message)
            .await
            .unwrap()
    );
}

async fn assert_delivery_recovers_after_reopen(session: &Session) {
    assert_eq!(
        ledger::settings(session).await.unwrap().muted[&CHANNEL],
        ChannelMute::Until { expires_at_us: 100 }
    );
    let resources = PolicyResources::from_snapshot(&session.inner.resources.borrow());
    assert!(matches!(
        deliver::deliver_with_resources(session, session.generation(), candidate(), &resources)
            .await
            .unwrap(),
        DeliveryOutcome::Handled(Some(_))
    ));
    assert!(
        ledger::is_claimed(session, session.generation(), candidate().message)
            .await
            .unwrap()
    );
    assert!(matches!(
        deliver::deliver_with_resources(session, session.generation(), candidate(), &resources)
            .await
            .unwrap(),
        DeliveryOutcome::Handled(None)
    ));
}
