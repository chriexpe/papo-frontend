//! The push journal upgrade preserves existing cleanup progress and the non-reused job allocator.

#[test]
fn legacy_secret_step_runs_local_purge_and_preserves_deleted_job_high_water() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection
        .execute_batch(include_str!("state_v1.sql"))
        .unwrap();
    for schema in [
        include_str!("state_v2.sql"),
        include_str!("state_v3.sql"),
        include_str!("state_v4.sql"),
        include_str!("state_v5.sql"),
        include_str!("state_v6.sql"),
        include_str!("state_v7.sql"),
        include_str!("state_v8.sql"),
    ] {
        connection.execute_batch(schema).unwrap();
    }
    connection.execute_batch(
        "INSERT INTO servers(id,canonical_address,position,added_at_us) VALUES(zeroblob(16),'https://example.invalid',0,0);
         INSERT INTO accounts(server_id,user_id,username,position,created_at_us,hidden) VALUES(zeroblob(16),zeroblob(16),'fixture',0,0,1);
         INSERT INTO removal_jobs(id,server_id,user_id) VALUES(100,zeroblob(16),NULL);
         DELETE FROM removal_jobs WHERE id=100;
         INSERT INTO removal_jobs(id,server_id,user_id,step,failure) VALUES(7,zeroblob(16),zeroblob(16),1,5);"
    ).unwrap();
    connection
        .execute_batch(include_str!("state_v9.sql"))
        .unwrap();
    let row = connection
        .query_row(
            "SELECT step,mode,push_state,logout_done FROM removal_jobs WHERE id=7",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, bool>(3)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(row, (2, 0, 0, true));
    connection
        .execute(
            "INSERT INTO removal_jobs(server_id,user_id) VALUES(zeroblob(16),NULL)",
            [],
        )
        .unwrap();
    assert_eq!(connection.last_insert_rowid(), 101);
    let columns = connection
        .prepare("PRAGMA table_info(push_registrations)")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(1))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        columns,
        [
            "id",
            "server_id",
            "user_id",
            "credential_generation",
            "token_fingerprint",
            "phase",
            "fence",
            "attempt"
        ]
    );
}
