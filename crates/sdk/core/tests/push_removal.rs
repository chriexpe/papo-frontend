//! Recoverable push removal through the public SDK and real loopback HTTP transport.
//! Provider delivery is outside this fixture; PostgreSQL ownership is proved in papo-api.
#![cfg(feature = "test-support")]

#[path = "push_removal/fences.rs"]
mod fences;
mod fixture;
#[path = "push_removal/recovery.rs"]
mod recovery;
#[path = "push_removal/success.rs"]
mod success;

use fixture::{Fixture, Result, login, online, register};
use papo_sdk::{
    AccountId, ClientHandle, PushDevice, PushRegistration, Session, UnixMicros,
    removal::{RemovalJob, RemovalTarget},
    secret::SecretKey,
};

const ROUTE: &str = "/users/me/push-device";
const TOKEN: &str = "synthetic-r5-original-provider-token";

async fn setup(fixture: &Fixture) -> Result<Session> {
    let handle = fixture.client().handle();
    let server = handle
        .add_server(&fixture.server().base_url(), UnixMicros(0))
        .await?
        .id;
    let auth = handle.auth(server)?;
    register(&auth, "push-remove").await?;
    let session = login(&auth, "push-remove").await?;
    online(&session).await?;
    Ok(session)
}

fn device(token: &str) -> PushDevice {
    PushDevice {
        token: token.into(),
        platform: "android".into(),
        device_name: None,
        provider: "fcm".into(),
        app_id: papo_test_server::SERVED_PUSH_APP.into(),
    }
}

fn secret_key(handle: &ClientHandle, account: AccountId) -> Result<SecretKey> {
    let registry = handle.subscribe_registry().borrow().clone();
    let saved = registry
        .accounts
        .iter()
        .find(|saved| saved.id == account)
        .ok_or("saved account")?;
    Ok(SecretKey::new(account, saved.credential_generation))
}

fn pending(handle: &ClientHandle, account: AccountId) -> Result<RemovalJob> {
    handle
        .subscribe_registry()
        .borrow()
        .removals
        .iter()
        .find(|job| job.target == RemovalTarget::Account(account))
        .cloned()
        .ok_or_else(|| "pending removal".into())
}

fn attempts(fixture: &Fixture) -> Result<i64> {
    let connection = rusqlite::Connection::open(fixture.profile.path().join("state.sqlite"))?;
    Ok(connection.query_row(
        "SELECT coalesce(sum(attempt),0) FROM push_registrations",
        [],
        |row| row.get(0),
    )?)
}

fn private_rows(fixture: &Fixture, account: AccountId) -> Result<i64> {
    let connection = rusqlite::Connection::open(fixture.profile.path().join("state.sqlite"))?;
    let mut rows = 0;
    for table in [
        "drafts",
        "operations",
        "read_points",
        "notification_ledger",
        "notification_state",
    ] {
        rows += connection.query_row(
            &format!("SELECT count(*) FROM {table} WHERE server_id=?1 AND user_id=?2"),
            rusqlite::params![account.server().as_bytes(), account.user().as_bytes()],
            |row| row.get::<_, i64>(0),
        )?;
    }
    Ok(rows)
}
