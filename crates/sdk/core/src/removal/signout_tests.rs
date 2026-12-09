//! Sign-out keeps saved data while allocating through the guarded state writer.

use crate::{
    AccountId, ServerAddress, StorageError, UnixMicros,
    removal::{PushCleanupStatus, RemovalJob, RemovalStep},
    secret::CredentialGeneration,
    storage_tests::{Fixture, account, address},
};
use rusqlite::params;

#[test]
fn signout_preserves_saved_rows_and_never_reuses_its_credential_generation() {
    let mut fixture = Fixture::new();
    let server = address(1);
    let owner = account(&server, 1);
    let expected = fixture.runtime().block_on(async {
        let high_water = prepare_saved_account(&fixture, &server, owner).await;
        let registry = fixture.storage().registry();
        let jobs = fixture.storage().removals();
        registry.set_rotation_pending(owner, true).await.unwrap();
        let mut expected = registry.accounts(server.id()).await.unwrap().remove(0);
        jobs.begin_sign_out(owner).await.unwrap();
        let job = jobs.resume().await.unwrap().remove(0);
        assert_eq!(job.step, RemovalStep::RemotePush);
        assert_eq!(job.push, PushCleanupStatus::NoTrackedRegistration);
        jobs.complete_logout(job.id).await.unwrap();
        assert_eq!(jobs.resume().await.unwrap(), [] as [RemovalJob; 0]);
        let saved = registry.accounts(server.id()).await.unwrap().remove(0);
        assert!(saved.credential_generation.get() > high_water.get());
        expected.credential_generation = saved.credential_generation;
        assert_eq!(saved, expected);
        assert!(!registry.rotation_pending(owner).await.unwrap());
        expected
    });
    fixture.reopen();
    fixture.runtime().block_on(async {
        assert_eq!(
            fixture
                .storage()
                .registry()
                .accounts(server.id())
                .await
                .unwrap(),
            std::slice::from_ref(&expected)
        );
        assert_eq!(
            saved_payload(&fixture, owner).await,
            (7, "saved draft".into())
        );
        let jobs = fixture.storage().removals();
        jobs.begin_account(owner).await.unwrap();
        assert_eq!(jobs.resume().await.unwrap(), [] as [RemovalJob; 0]);
    });
    fixture.reopen();
    fixture.runtime().block_on(async {
        let recreated = fixture
            .storage()
            .registry()
            .add_account(owner, "fresh".into(), None, None, true, UnixMicros(125))
            .await
            .unwrap();
        assert!(recreated.get() > expected.credential_generation.get());
    });
}

async fn prepare_saved_account(
    fixture: &Fixture,
    server: &ServerAddress,
    owner: AccountId,
) -> CredentialGeneration {
    let registry = fixture.storage().registry();
    registry
        .add_server(server.clone(), UnixMicros(1))
        .await
        .unwrap();
    registry
        .add_account(
            owner,
            "saved".into(),
            Some("Display".into()),
            Some("avatar".into()),
            true,
            UnixMicros(123),
        )
        .await
        .unwrap();
    let retired = account(server, 2);
    let high_water = registry
        .add_account(
            retired,
            "retired".into(),
            None,
            None,
            false,
            UnixMicros(124),
        )
        .await
        .unwrap();
    let jobs = fixture.storage().removals();
    jobs.begin_account(retired).await.unwrap();
    assert_eq!(jobs.resume().await.unwrap(), [] as [RemovalJob; 0]);
    registry.writer.write(move |tx| -> Result<(), StorageError> {
        tx.execute(
            "UPDATE accounts SET position=7 WHERE server_id=?1 AND user_id=?2",
            params![owner.server().as_bytes(), owner.user().as_bytes()],
        )?;
        tx.execute(
            "INSERT INTO drafts(server_id,user_id,channel_id,text,mentions,updated_at_us) VALUES(?1,?2,zeroblob(16),'saved draft',x'',1)",
            params![owner.server().as_bytes(), owner.user().as_bytes()],
        )?;
        Ok(())
    }).await.unwrap();
    high_water
}

async fn saved_payload(fixture: &Fixture, owner: AccountId) -> (i64, String) {
    let registry = fixture.storage().registry();
    registry.readers.query(registry.path.clone(), move |tx| {
        tx.query_row(
            "SELECT a.position,d.text FROM accounts a JOIN drafts d ON d.server_id=a.server_id AND d.user_id=a.user_id WHERE a.server_id=?1 AND a.user_id=?2",
            params![owner.server().as_bytes(), owner.user().as_bytes()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    }).await.unwrap()
}
