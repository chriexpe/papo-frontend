//! Durable dispatch evidence is tested at actual FULL storage commits and reopen boundaries.

use super::record::{Answer, Fence, Mutation, Phase, fingerprint};
use crate::{
    UnixMicros,
    secret::SecretKey,
    storage_tests::{Fixture, account, address},
};

async fn prepared(fixture: &Fixture) -> super::record::Registration {
    let server = address(1);
    let account = account(&server, 1);
    let registry = fixture.storage().registry();
    registry.add_server(server, UnixMicros(0)).await.unwrap();
    let generation = registry
        .add_account(account, "fixture".into(), None, None, true, UnixMicros(0))
        .await
        .unwrap();
    registry
        .prepare_push(
            SecretKey::new(account, generation),
            fingerprint("synthetic"),
            Phase::Prepared,
        )
        .await
        .unwrap()
}

#[test]
fn delete_replay_start_preserves_an_unsettled_put_fence_through_reopen() {
    let mut fixture = Fixture::new();
    fixture.runtime().block_on(async {
        let registration = prepared(&fixture).await;
        let registry = fixture.storage().registry();
        let server = registration.account().server();
        // This is the durable before-image if PUT's response is lost or its settlement
        // transaction fails: only the original dispatch marker has committed.
        registry
            .start_push_attempt(registration, Mutation::Register)
            .await
            .unwrap();
        let marker = registry.push_records(server).await.unwrap().remove(0);
        assert_eq!(marker.phase, Phase::Registering);
        assert_eq!(marker.fence, Fence::None);
        let replay = registry
            .start_push_attempt(marker, Mutation::Delete)
            .await
            .unwrap();
        assert_eq!(replay.registration.fence, Fence::Register);
        // The stronger fence must already be durable, not only remembered by the replay future.
        let durable = registry.push_records(server).await.unwrap().remove(0);
        assert_eq!(durable.phase, Phase::Deleting);
        assert_eq!(durable.fence, Fence::Register);
    });
    fixture.reopen();
    fixture.runtime().block_on(async {
        let registry = fixture.storage().registry();
        let recovered = registry
            .push_records(address(1).id())
            .await
            .unwrap()
            .remove(0);
        assert_eq!(recovered.phase, Phase::Unknown);
        assert_eq!(recovered.fence, Fence::Register);
        assert_eq!(recovered.attempt, 2);
        let replay = registry
            .start_push_attempt(recovered, Mutation::Delete)
            .await
            .unwrap();
        let acknowledged = registry
            .finish_push_attempt(replay, Answer::Acknowledged)
            .await
            .unwrap();
        assert_eq!(acknowledged.phase, Phase::Unknown);
        assert_eq!(acknowledged.fence, Fence::Register);
        registry.forget_push(acknowledged.key).await.unwrap();
        let forgotten = registry
            .push_records(address(1).id())
            .await
            .unwrap()
            .remove(0);
        assert_eq!(forgotten.phase, Phase::Forgotten);
        assert_eq!(forgotten.fence, Fence::Register);
    });
}

#[test]
fn the_original_acknowledgment_settles_only_its_own_admitted_revision() {
    let fixture = Fixture::new();
    fixture.runtime().block_on(async {
        let registration = prepared(&fixture).await;
        let registry = fixture.storage().registry();
        let put = registry
            .start_push_attempt(registration, Mutation::Register)
            .await
            .unwrap();
        let registered = registry
            .finish_push_attempt(put, Answer::Acknowledged)
            .await
            .unwrap();
        assert_eq!(registered.phase, Phase::Registered);
        assert_eq!(registered.fence, Fence::None);
        let delete = registry
            .start_push_attempt(registered, Mutation::Delete)
            .await
            .unwrap();
        let removed = registry
            .finish_push_attempt(delete, Answer::Acknowledged)
            .await
            .unwrap();
        assert_eq!(removed.phase, Phase::Deleted);
        assert_eq!(removed.fence, Fence::None);
        registry.forget_push(removed.key).await.unwrap();
        assert!(
            registry
                .push_records(address(1).id())
                .await
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn definite_no_dispatch_has_no_stale_write_fence() {
    let fixture = Fixture::new();
    fixture.runtime().block_on(async {
        let registration = prepared(&fixture).await;
        let registry = fixture.storage().registry();
        let put = registry
            .start_push_attempt(registration, Mutation::Register)
            .await
            .unwrap();
        let refused = registry
            .finish_push_attempt(put, Answer::NotDispatched)
            .await
            .unwrap();
        assert_eq!(refused.phase, Phase::Retired);
        assert_eq!(refused.fence, Fence::None);
        let delete = registry
            .start_push_attempt(refused, Mutation::Delete)
            .await
            .unwrap();
        let pending = registry
            .finish_push_attempt(delete, Answer::NotDispatched)
            .await
            .unwrap();
        assert_eq!(pending.phase, Phase::Pending);
        assert_eq!(pending.fence, Fence::None);
    });
}

#[test]
fn reopening_an_interrupted_cleanup_publishes_unknown_without_replaying_it() {
    use crate::removal::{PushCleanupStatus, RemovalStep};

    let mut fixture = Fixture::new();
    let job_id = fixture.runtime().block_on(async {
        let registration = prepared(&fixture).await;
        let registry = fixture.storage().registry();
        let account = registration.account();
        let put = registry
            .start_push_attempt(registration, Mutation::Register)
            .await
            .unwrap();
        let registered = registry
            .finish_push_attempt(put, Answer::Acknowledged)
            .await
            .unwrap();
        let jobs = fixture.storage().removals();
        jobs.begin_account(account).await.unwrap();
        let job = jobs.resume().await.unwrap().remove(0);
        assert_eq!(job.step, RemovalStep::RemotePush);
        assert_eq!(job.push, PushCleanupStatus::Pending);
        // Interrupt after the FULL marker without settling the returned attempt.
        registry
            .start_push_attempt(registered, Mutation::Delete)
            .await
            .unwrap();
        job.id
    });
    fixture.reopen();
    fixture.runtime().block_on(async {
        let job = fixture
            .storage()
            .removals()
            .pending()
            .await
            .unwrap()
            .remove(0);
        assert_eq!(job.id, job_id);
        assert_eq!(job.push, PushCleanupStatus::Unknown);
        assert_eq!(job.step, RemovalStep::RemotePush);
        let record = fixture
            .storage()
            .registry()
            .push_records(address(1).id())
            .await
            .unwrap()
            .remove(0);
        assert_eq!(record.phase, Phase::Unknown);
        assert_eq!(record.fence, Fence::Delete);
        assert_eq!(record.attempt, 2);
        fixture
            .storage()
            .removals()
            .mark_local_forget(job_id)
            .await
            .unwrap();
    });
    fixture.reopen();
    fixture.runtime().block_on(async {
        assert_eq!(
            fixture
                .storage()
                .removals()
                .pending()
                .await
                .unwrap(),
            [] as [crate::removal::RemovalJob; 0]
        );
        let record = fixture
            .storage()
            .registry()
            .push_records(address(1).id())
            .await
            .unwrap()
            .remove(0);
        assert_eq!(record.phase, Phase::Forgotten);
        assert_eq!(record.fence, Fence::Delete);
        assert_eq!(record.attempt, 2);
    });
}
