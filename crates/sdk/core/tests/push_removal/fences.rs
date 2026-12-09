//! An acknowledgment of a replay cannot establish the completion of an earlier unknown write.

use super::*;
use papo_sdk::{NotificationError, removal::PushCleanupStatus, secret::test_store::Operation};
use papo_test_server::Config;

#[test]
fn unknown_retains_its_fence_across_restart_retry_forget_and_server_readdition() -> Result {
    let mut fixture = Fixture::new(Config::default())?;
    let (account, key, job_id) = fixture.run(async {
        let session = setup(&fixture).await?;
        let handle = fixture.client().handle();
        let account = session.account();
        let key = secret_key(&handle, account)?;
        session.notifications().register_push(device(TOKEN)).await?;
        fixture
            .server()
            .fail_next_rest("DELETE", ROUTE, 503)
            .await?;
        handle.remove_account(account).await?;
        let job = pending(&handle, account)?;
        assert_eq!(job.push, PushCleanupStatus::Unknown);
        assert_eq!(attempts(&fixture)?, 2);
        handle.retry_removals().await?;
        assert_eq!(attempts(&fixture)?, 2);
        Ok::<_, Box<dyn std::error::Error>>((account, key, job.id))
    })??;
    fixture.reopen()?;
    fixture.run(async {
        let handle = fixture.client().handle();
        assert_eq!(pending(&handle, account)?.push, PushCleanupStatus::Unknown);
        assert_eq!(attempts(&fixture)?, 2);
        // This new DELETE succeeds remotely, but cannot prove the old write has ended.
        assert_eq!(
            handle.retry_push_cleanup(job_id).await?,
            PushCleanupStatus::Unknown
        );
        assert!(fixture.server().push_owner(TOKEN).await.is_none());
        assert_eq!(attempts(&fixture)?, 3);
        handle.forget_removal_locally(job_id).await?;
        assert!(fixture.store.snapshot(key).is_none());
        handle.remove_server(account.server()).await?;
        let readded = handle
            .add_server(&fixture.server().base_url(), UnixMicros(2))
            .await?;
        assert_eq!(readded.id, account.server());
        let fresh = login(&handle.auth(readded.id)?, "push-remove").await?;
        online(&fresh).await?;
        assert_ne!(secret_key(&handle, account)?, key);
        assert_eq!(
            fresh.notifications().register_push(device(TOKEN)).await?,
            PushRegistration::TokenFenced
        );
        let writes = fixture.store.calls(Operation::Write);
        assert!(matches!(
            fresh
                .notifications()
                .register_push(device(&format!(" {TOKEN} ")))
                .await,
            Err(NotificationError::InvalidData)
        ));
        assert_eq!(fixture.store.calls(Operation::Write), writes);
        assert_eq!(attempts(&fixture)?, 3);
        assert_eq!(
            fresh
                .notifications()
                .register_push(device("synthetic-r5-rotated-token"))
                .await?,
            PushRegistration::Registered
        );
        handle.remove_server(account.server()).await?;
        assert_eq!(
            handle.subscribe_registry().borrow().removals,
            [] as [papo_sdk::removal::RemovalJob; 0]
        );
        assert!(
            fixture
                .server()
                .push_owner("synthetic-r5-rotated-token")
                .await
                .is_none()
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn unexpected_success_status_is_uncertain_for_registration_and_cleanup() -> Result {
    for method in ["PUT", "DELETE"] {
        let fixture = Fixture::new(Config::default())?;
        fixture.run(async {
            let session = setup(&fixture).await?;
            let handle = fixture.client().handle();
            if method == "DELETE" {
                session.notifications().register_push(device(TOKEN)).await?;
            }
            fixture
                .server()
                .queue_operation_response(method, ROUTE, 202, serde_json::json!({}))
                .await?;
            if method == "PUT" {
                assert_eq!(
                    session.notifications().register_push(device(TOKEN)).await?,
                    PushRegistration::Unknown
                );
            }
            handle.remove_account(session.account()).await?;
            let job = pending(&handle, session.account())?;
            assert_eq!(job.push, PushCleanupStatus::Unknown);
            let before = attempts(&fixture)?;
            handle.retry_removals().await?;
            assert_eq!(attempts(&fixture)?, before);
            handle.forget_removal_locally(job.id).await?;
            assert_eq!(
                handle.subscribe_registry().borrow().removals,
                [] as [papo_sdk::removal::RemovalJob; 0]
            );
            Ok::<_, Box<dyn std::error::Error>>(())
        })??;
        fixture.finish()?;
    }
    Ok(())
}

#[test]
fn an_unknown_registration_fence_covers_a_different_account_after_forget() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let original = setup(&fixture).await?;
        let handle = fixture.client().handle();
        fixture.server().fail_next_rest("PUT", ROUTE, 503).await?;
        assert_eq!(
            original
                .notifications()
                .register_push(device(TOKEN))
                .await?,
            PushRegistration::Unknown
        );
        handle.remove_account(original.account()).await?;
        let job = pending(&handle, original.account())?;
        assert_eq!(job.push, PushCleanupStatus::Unknown);
        // Removal did not automatically send a DELETE for the unresolved PUT.
        assert_eq!(attempts(&fixture)?, 1);
        handle.forget_removal_locally(job.id).await?;
        let auth = handle.auth(original.account().server())?;
        register(&auth, "push-other").await?;
        let other = login(&auth, "push-other").await?;
        online(&other).await?;
        assert_ne!(other.account(), original.account());
        assert_eq!(
            other.notifications().register_push(device(TOKEN)).await?,
            PushRegistration::TokenFenced
        );
        assert_eq!(attempts(&fixture)?, 1);
        assert_eq!(
            other
                .notifications()
                .register_push(device("synthetic-distinct-provider-token"))
                .await?,
            PushRegistration::Registered
        );
        handle.remove_server(original.account().server()).await?;
        assert_eq!(
            handle.subscribe_registry().borrow().removals,
            [] as [papo_sdk::removal::RemovalJob; 0]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
