//! Original acknowledgments, finite no-push removal, protected renewal and saved sign-out state.

use super::*;
use papo_sdk::{
    ClientError, DataRoot, DraftBody, OutgoingMessage, Uuid,
    removal::{PushCleanupStatus, RemovalStep},
    secret::{
        SecretStoreError,
        test_store::{Behavior, Operation},
    },
};
use papo_test_server::Config;

#[test]
fn local_private_purge_precedes_remote_ack_and_final_server_removal() -> Result {
    let fixture = Fixture::new(Config::default())?;
    let exports = tempfile::tempdir()?;
    let export = exports.path().join("user-export.bin");
    std::fs::write(&export, b"user-owned export")?;
    fixture.run(async {
        let session = setup(&fixture).await?;
        let handle = fixture.client().handle();
        let account = session.account();
        let key = secret_key(&handle, account)?;
        let composer = session.outgoing().composer(Uuid::from_u128(1));
        composer
            .save(
                1,
                DraftBody {
                    message: OutgoingMessage {
                        content: "private draft".into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                UnixMicros(1),
            )
            .await?;
        assert!(private_rows(&fixture, account)? > 0);
        assert_eq!(
            session.notifications().register_push(device(TOKEN)).await?,
            PushRegistration::Registered
        );
        let mut hold = fixture.server().hold_next_request("DELETE", ROUTE).await?;
        let owner = handle.clone();
        let removal = tokio::spawn(async move { owner.remove_account(account).await });
        hold.wait_started().await?;
        assert!(session.is_closed());
        assert!(composer.is_closed());
        assert_eq!(
            handle.subscribe_registry().borrow().accounts,
            [] as [papo_sdk::SavedAccount; 0]
        );
        assert!(matches!(
            handle.session(account),
            Err(ClientError::NotFound)
        ));
        assert_eq!(private_rows(&fixture, account)?, 0);
        assert!(
            !DataRoot::new(fixture.profile.path())
                .account_cache(account)
                .exists()
        );
        assert_eq!(pending(&handle, account)?.step, RemovalStep::RemotePush);
        assert!(fixture.store.snapshot(key).is_some());
        assert_eq!(
            fixture.server().push_owner(TOKEN).await,
            Some(account.user().to_string())
        );
        assert_eq!(std::fs::read(&export)?, b"user-owned export");
        // The server finalizer can join an already admitted account job. Its captured
        // cleanup ID may be retired by that original request before it acquires push serial.
        let mut registry = handle.subscribe_registry();
        let owner = handle.clone();
        let server_removal =
            tokio::spawn(async move { owner.remove_server(account.server()).await });
        registry
            .wait_for(|snapshot| snapshot.servers.is_empty())
            .await?;
        hold.release();
        removal.await??;
        server_removal.await??;
        assert!(fixture.store.snapshot(key).is_none());
        assert!(fixture.server().push_owner(TOKEN).await.is_none());
        assert_eq!(
            handle.subscribe_registry().borrow().removals,
            [] as [papo_sdk::removal::RemovalJob; 0]
        );
        let snapshot = handle.subscribe_registry().borrow().clone();
        assert!(
            snapshot.servers.is_empty()
                && snapshot.accounts.is_empty()
                && snapshot.removals.is_empty()
        );
        assert!(export.exists());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn renewal_and_restart_preserve_the_original_protected_registration() -> Result {
    let mut fixture = Fixture::new(Config::default())?;
    let (account, key) = fixture.run(async {
        let session = setup(&fixture).await?;
        let key = secret_key(&fixture.client().handle(), session.account())?;
        session.notifications().register_push(device(TOKEN)).await?;
        session.auth().refresh().await?;
        let protected = fixture.store.snapshot(key).ok_or("protected record")?;
        assert!(
            protected
                .expose()
                .windows(TOKEN.len())
                .any(|window| window == TOKEN.as_bytes())
        );
        for suffix in ["", "-wal", "-shm"] {
            let path = fixture.profile.path().join(format!("state.sqlite{suffix}"));
            if let Ok(bytes) = std::fs::read(path) {
                assert!(
                    !bytes
                        .windows(TOKEN.len())
                        .any(|window| window == TOKEN.as_bytes())
                );
            }
        }
        Ok::<_, Box<dyn std::error::Error>>((session.account(), key))
    })??;
    fixture.reopen()?;
    fixture.run(async {
        let handle = fixture.client().handle();
        let session = handle.session(account)?;
        online(&session).await?;
        // Shutdown/reconnect did not unregister; recovery needs no fresh host token.
        assert_eq!(
            fixture.server().push_owner(TOKEN).await,
            Some(account.user().to_string())
        );
        assert_eq!(attempts(&fixture)?, 1);
        // A still-unexpired cookie can be refused. Restricted cleanup must reuse the
        // shared bounded rejection-trigger renewal, not remain stuck on the same cookie.
        let writes = fixture.store.calls(Operation::Write);
        fixture
            .server()
            .fail_next_rest("GET", "/auth/whoami", 401)
            .await?;
        handle.remove_account(account).await?;
        assert!(fixture.store.calls(Operation::Write) > writes);
        assert!(fixture.store.snapshot(key).is_none());
        assert!(fixture.server().push_owner(TOKEN).await.is_none());
        assert_eq!(
            handle.subscribe_registry().borrow().removals,
            [] as [papo_sdk::removal::RemovalJob; 0]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn no_tracked_registration_is_precise_and_finite_without_a_provider_token() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let session = setup(&fixture).await?;
        let handle = fixture.client().handle();
        fixture.store.push(
            Operation::Delete,
            Behavior::Fail(SecretStoreError::Unavailable),
        );
        handle.remove_account(session.account()).await?;
        let job = pending(&handle, session.account())?;
        assert_eq!(job.push, PushCleanupStatus::NoTrackedRegistration);
        assert_eq!(job.step, RemovalStep::Secrets);
        assert_eq!(attempts(&fixture)?, 0);
        handle.retry_removals().await?;
        assert_eq!(
            handle.subscribe_registry().borrow().removals,
            [] as [papo_sdk::removal::RemovalJob; 0]
        );
        handle.remove_server(session.account().server()).await?;
        assert_eq!(
            handle.subscribe_registry().borrow().servers,
            [] as [papo_sdk::SavedServer; 0]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn signout_erases_the_old_key_and_keeps_saved_draft_semantics() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let session = setup(&fixture).await?;
        let handle = fixture.client().handle();
        let account = session.account();
        let old_key = secret_key(&handle, account)?;
        let channel = Uuid::from_u128(2);
        session
            .outgoing()
            .composer(channel)
            .save(
                1,
                DraftBody {
                    message: OutgoingMessage {
                        content: "saved composition".into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                UnixMicros(1),
            )
            .await?;
        session.notifications().register_push(device(TOKEN)).await?;
        session.auth().logout().await?;
        assert!(session.is_closed());
        assert!(fixture.store.snapshot(old_key).is_none());
        assert!(fixture.server().push_owner(TOKEN).await.is_none());
        let fresh_key = secret_key(&handle, account)?;
        assert_ne!(old_key, fresh_key);
        assert!(private_rows(&fixture, account)? > 0);
        let fresh = login(&handle.auth(account.server())?, "push-remove").await?;
        assert_eq!(fresh.account(), account);
        assert!(matches!(
            session.auth().logout().await,
            Err(ClientError::Closed)
        ));
        assert!(!fresh.is_closed());
        assert_eq!(
            fresh
                .outgoing()
                .composer(channel)
                .load()
                .await?
                .ok_or("saved draft")?
                .body
                .message
                .content,
            "saved composition"
        );
        assert_eq!(
            handle.subscribe_registry().borrow().removals,
            [] as [papo_sdk::removal::RemovalJob; 0]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
