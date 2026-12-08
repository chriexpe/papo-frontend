//! Selection on an actual bridge and SQLite profile, with the Rune registry view held back.

use super::*;

/// Freeze delivery of registry snapshots to Rune while the SDK has already committed B.
/// A notification queues B, then the person explicitly picks A from the still-shown row.
#[test]
fn picking_the_shown_account_after_a_notification_wins_in_the_reopened_registry()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::sdk_bridge::{Bridge, Callback, Post, Profile};
    use papo_sdk::secret::test_store::ScriptedSecretStore;
    use papo_sdk::{Client, ClientConfig, DataRoot};
    use papo_test_server::{Config, TestServer};
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    struct Mailbox(mpsc::Sender<Callback<Shell>>);
    impl Post<Shell> for Mailbox {
        fn post(&self, callback: Callback<Shell>) {
            let _ = self.0.send(callback);
        }
    }

    let directory = tempfile::tempdir()?;
    let data = DataRoot::new(directory.path());
    let secrets = Arc::new(ScriptedSecretStore::default());
    let config = ClientConfig {
        insecure_loopback: true,
        ..ClientConfig::default()
    };
    let server_runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let server = server_runtime.block_on(TestServer::start(Config::default()))?;
    let mut client = Client::open(data.clone(), secrets.clone(), config.clone())?;
    let (first, second) = client.block_on(seed_accounts(client.handle(), &server.base_url()))??;
    client.shutdown()?;
    drop(client);

    let mut first_row = ana("Lumen");
    first_row.id = first;
    let mut second_row = bia();
    second_row.id = second;
    let mut list = lumen(first_row.clone());
    list.servers[0].id = first.server();
    list.servers[0].accounts = vec![first_row, second_row];
    let mut rt = app_on(list);
    let (outbox, inbox) = mpsc::channel();
    let bridge = Bridge::start(
        Profile {
            root: data.clone(),
            secrets: secrets.clone(),
            config: config.clone(),
        },
        Arc::new(Mailbox(outbox)),
    )?;
    let opened = inbox.recv_timeout(Duration::from_secs(30))?;
    rt.update_if(opened);
    assert!(rt.state.sdk.is_some());
    let held = rt
        .state
        .registry_writes()
        .try_lock_owned()
        .expect("the test holds the selection lane");
    rt.update(|shell, tx| {
        assert!(!shell.open_notified(notified(second, MEDIA), tx));
        shell.pick_account(first, tx);
        assert!(shell.waiting_notified.is_none());
    });
    drop(held);
    bridge.shutdown();
    // The window and its queued callbacks can retain subscribers and session handles.
    drop((rt, inbox));
    let mut reopened = Client::open(data, secrets, config)?;
    assert_eq!(
        reopened
            .handle()
            .subscribe_registry()
            .borrow()
            .accounts
            .iter()
            .find(|row| row.active)
            .map(|row| row.id),
        Some(first)
    );
    reopened.shutdown()?;
    server_runtime.block_on(server.shutdown())?;
    Ok(())
}

async fn seed_accounts(
    handle: papo_sdk::ClientHandle,
    address: &str,
) -> Result<(AccountId, AccountId), papo_sdk::ClientError> {
    use papo_sdk::{ClientError, LoginRequest, RegisterRequest, UnixMicros};
    let id = handle.add_server(address, UnixMicros(0)).await?.id;
    let auth = handle.auth(id)?;
    let register = |name: &'static str| {
        let auth = auth.clone();
        async move {
            let username = name.to_owned();
            let password = "A".repeat(20) + "a1!";
            auth.register(RegisterRequest {
                username: username.clone(),
                password: password.clone(),
            })
            .await?;
            auth.login_preserving_active_account(LoginRequest { username, password }, UnixMicros(0))
                .await
        }
    };
    let first = register("first").await?;
    let second = register("second").await?;
    let active = || {
        handle
            .subscribe_registry()
            .borrow()
            .accounts
            .iter()
            .find(|saved| saved.active)
            .map(|saved| saved.id)
    };
    assert_eq!(
        active(),
        Some(first.account()),
        "a slow new login preserves the current selection"
    );
    let replacement = auth
        .login_preserving_active_account(
            LoginRequest {
                username: "second".into(),
                password: "A".repeat(20) + "a1!",
            },
            UnixMicros(0),
        )
        .await?;
    assert!(matches!(
        second.make_active().await,
        Err(ClientError::Superseded)
    ));
    replacement.make_active().await?;
    assert_eq!(active(), Some(second.account()));
    Ok((first.account(), second.account()))
}
