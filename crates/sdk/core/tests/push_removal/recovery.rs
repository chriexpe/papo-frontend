//! Cold recovery preserves exact remote evidence; local progress never replays a mutation.

use super::*;
use papo_sdk::{
    ClientError,
    removal::{PushCleanupFailure, PushCleanupStatus, RemovalStep},
};
use papo_test_server::Config;

#[test]
fn rejected_cleanup_survives_restart_and_blocks_replacement_until_explicit_retry() -> Result {
    let mut fixture = Fixture::new(Config::default())?;
    let (account, key, job_id) = fixture.run(async {
        let session = setup(&fixture).await?;
        let handle = fixture.client().handle();
        let account = session.account();
        let key = secret_key(&handle, account)?;
        session.notifications().register_push(device(TOKEN)).await?;
        fixture.server().fail_next_rest("DELETE", ROUTE, 403).await?;
        handle.remove_account(account).await?;
        let job = pending(&handle, account)?;
        assert_eq!(job.push, PushCleanupStatus::Pending);
        assert_eq!(job.push_failure, Some(PushCleanupFailure::Rejected { status: 403 }));
        assert_eq!(job.step, RemovalStep::RemotePush);
        assert!(fixture.store.snapshot(key).is_some());
        assert_eq!(private_rows(&fixture, account)?, 0);
        assert!(matches!(login(&handle.auth(account.server())?, "push-remove").await,
            Err(error) if matches!(error.downcast_ref::<ClientError>(), Some(ClientError::RemovalPending { job_id }) if *job_id == job.id)));
        Ok::<_, Box<dyn std::error::Error>>((account, key, job.id))
    })??;
    let dispatched = attempts(&fixture)?;
    fixture.reopen()?;
    fixture.run(async {
        let handle = fixture.client().handle();
        assert_eq!(
            handle.subscribe_registry().borrow().accounts,
            [] as [papo_sdk::SavedAccount; 0]
        );
        assert!(matches!(
            handle.session(account),
            Err(ClientError::NotFound)
        ));
        assert_eq!(pending(&handle, account)?.id, job_id);
        assert_eq!(pending(&handle, account)?.push, PushCleanupStatus::Pending);
        assert_eq!(attempts(&fixture)?, dispatched);
        handle.retry_removals().await?;
        assert_eq!(attempts(&fixture)?, dispatched);
        assert_eq!(
            handle.retry_push_cleanup(job_id).await?,
            PushCleanupStatus::Removed
        );
        assert!(fixture.store.snapshot(key).is_none());
        assert!(fixture.server().push_owner(TOKEN).await.is_none());
        assert_eq!(
            handle.subscribe_registry().borrow().removals,
            [] as [papo_sdk::removal::RemovalJob; 0]
        );
        let fresh = login(&handle.auth(account.server())?, "push-remove").await?;
        assert_eq!(fresh.account(), account);
        assert_ne!(secret_key(&handle, account)?, key);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn undispatched_offline_cleanup_is_pending_and_local_forget_is_finite() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let session = setup(&fixture).await?;
        let handle = fixture.client().handle();
        let account = session.account();
        let key = secret_key(&handle, account)?;
        session.notifications().register_push(device(TOKEN)).await?;
        fixture.server().stop_accepting().await;
        handle.remove_account(account).await?;
        let job = pending(&handle, account)?;
        assert_eq!(job.push, PushCleanupStatus::Pending);
        assert_eq!(job.push_failure, Some(PushCleanupFailure::NotDispatched));
        // Verification never reached the origin, so no DELETE dispatch marker was needed.
        assert_eq!(attempts(&fixture)?, 1);
        assert!(session.is_closed());
        assert!(fixture.store.snapshot(key).is_some());
        handle.forget_removal_locally(job.id).await?;
        assert!(fixture.store.snapshot(key).is_none());
        assert_eq!(
            handle.subscribe_registry().borrow().removals,
            [] as [papo_sdk::removal::RemovalJob; 0]
        );
        // The fixture still knows the original registration. Local completion is no remote claim.
        assert_eq!(
            fixture.server().push_owner(TOKEN).await,
            Some(account.user().to_string())
        );
        handle.remove_server(account.server()).await?;
        assert_eq!(
            handle.subscribe_registry().borrow().servers,
            [] as [papo_sdk::SavedServer; 0]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn only_pinned_acknowledgment_shapes_finalize_tracked_cleanup() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let session = setup(&fixture).await?;
        let handle = fixture.client().handle();
        let account = session.account();
        session.notifications().register_push(device(TOKEN)).await?;
        fixture
            .server()
            .queue_operation_response("DELETE", ROUTE, 404, serde_json::json!({}))
            .await?;
        handle.remove_account(account).await?;
        let job = pending(&handle, account)?;
        assert_eq!(job.push, PushCleanupStatus::Pending);
        assert_eq!(
            job.push_failure,
            Some(PushCleanupFailure::Rejected { status: 404 })
        );
        assert_eq!(
            fixture.server().push_owner(TOKEN).await,
            Some(account.user().to_string())
        );
        // An original structured owner-scoped not-found is meaningful; a generic proxy404 was not.
        fixture.server().queue_operation_response("DELETE", ROUTE, 404, serde_json::json!({
            "type": "https://fixture.invalid/errors/not-found", "title": "Not found", "status": 404
        })).await?;
        assert_eq!(
            handle.retry_push_cleanup(job.id).await?,
            PushCleanupStatus::Removed
        );
        assert_eq!(
            handle.subscribe_registry().borrow().removals,
            [] as [papo_sdk::removal::RemovalJob; 0]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn local_forget_waits_for_fenced_platform_erasure_before_allowing_replacement() -> Result {
    use papo_sdk::{
        removal::RemovalFailureKind,
        secret::test_store::{Behavior, Operation},
    };
    use std::time::Duration;

    let mut fixture = Fixture::new(Config::default())?;
    fixture.config.credential_timeout = Duration::from_millis(50);
    fixture.reopen()?;
    fixture.run(async {
        let session = setup(&fixture).await?;
        let handle = fixture.client().handle();
        let account = session.account();
        let key = secret_key(&handle, account)?;
        session.notifications().register_push(device(TOKEN)).await?;
        fixture.server().fail_next_rest("DELETE", ROUTE, 503).await?;
        handle.remove_account(account).await?;
        let job = pending(&handle, account)?;
        fixture.store.push(Operation::Delete, Behavior::Detached(Duration::from_secs(2)));
        handle.forget_removal_locally(job.id).await?;
        let erasing = pending(&handle, account)?;
        assert_eq!(erasing.push, PushCleanupStatus::LocallyForgotten);
        assert_eq!(erasing.step, RemovalStep::Secrets);
        assert_eq!(erasing.failure, Some(RemovalFailureKind::SecretUncertain));
        assert_eq!(handle.subscribe_registry().borrow().accounts, [] as [papo_sdk::SavedAccount; 0]);
        assert!(fixture.store.snapshot(key).is_some());
        assert!(matches!(login(&handle.auth(account.server())?, "push-remove").await,
            Err(error) if matches!(error.downcast_ref::<ClientError>(), Some(ClientError::RemovalPending { .. }))));
        tokio::time::timeout(Duration::from_secs(5), async {
            while fixture.store.snapshot(key).is_some() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await?;
        handle.retry_removals().await?;
        assert_eq!(handle.subscribe_registry().borrow().removals, [] as [papo_sdk::removal::RemovalJob; 0]);
        assert_eq!(fixture.store.calls(Operation::Delete), 1);
        let replacement = login(&handle.auth(account.server())?, "push-remove").await?;
        assert_ne!(secret_key(&handle, account)?, key);
        online(&replacement).await?;
        assert_eq!(replacement.notifications().register_push(device(TOKEN)).await?, PushRegistration::TokenFenced);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
