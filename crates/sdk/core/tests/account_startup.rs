//! Cold account restoration across independent loopback servers and the public client lifecycle.

#![cfg(feature = "test-support")]
mod fixture;

use fixture::{Fixture, Result, login, online, register};
use papo_sdk::{AccountId, ClientHandle, UnixMicros};
use papo_test_server::Config;
use std::time::{Duration, Instant};

async fn add(client: &ClientHandle, url: &str, username: &str) -> Result<AccountId> {
    let server = client.add_server(url, UnixMicros(0)).await?.id;
    let auth = client.auth(server)?;
    register(&auth, username).await?;
    let session = login(&auth, username).await?;
    online(&session).await?;
    Ok(session.account())
}

fn seed_pair(f: &Fixture, other: &Fixture) -> Result<(AccountId, AccountId)> {
    f.run(async {
        let client = f.client().handle();
        let first = add(&client, &f.server().base_url(), "first-account").await?;
        let second = add(&client, &other.server().base_url(), "second-account").await?;
        Ok((first, second))
    })?
}

#[test]
fn two_healthy_accounts_can_be_used_after_a_normal_profile_restart() -> Result {
    let mut f = Fixture::new(Config::default())?;
    let other = Fixture::new(Config::default())?;
    let (first, second) = seed_pair(&f, &other)?;
    f.close_client()?;
    let start = Instant::now();
    f.reopen_local()?;
    let opened = start.elapsed();
    f.run(async {
        let handle = f.client().handle();
        let first = handle.wait_for_session(first).await?;
        let second = handle.wait_for_session(second).await?;
        tokio::try_join!(online(&first), online(&second))?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    eprintln!(
        "healthy pair: open={opened:?}, both_online={:?}",
        start.elapsed()
    );
    other.finish()?;
    f.finish()
}

#[test]
fn a_held_account_does_not_block_local_open_a_healthy_account_or_shutdown() -> Result {
    let mut f = Fixture::new(Config::default())?;
    let other = Fixture::new(Config::default())?;
    let (slow, healthy) = seed_pair(&f, &other)?;
    f.config.request_timeout = Duration::from_secs(45);
    let mut held = f.run(f.server().hold_next_rest("GET", "/auth/whoami"))??;
    f.close_client()?;
    let (done, finished) = std::sync::mpsc::channel();
    let (entered, in_flight) = std::sync::mpsc::channel();
    let release = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(held.wait_started()).unwrap();
        entered.send(()).unwrap();
        let _ = finished.recv_timeout(Duration::from_secs(30));
        held.release();
    });
    let started = Instant::now();
    f.reopen_local()?;
    let opened = started.elapsed();
    let local = f.client().handle();
    f.run(async {
        let ready = local.wait_for_session(healthy).await?;
        online(&ready).await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    let healthy_online = started.elapsed();
    in_flight.recv_timeout(Duration::from_secs(5))?;
    let inaccessible = matches!(local.session(slow), Err(papo_sdk::ClientError::Unverified));
    let closing = Instant::now();
    f.close_client()?;
    let shutdown = closing.elapsed();
    let _ = done.send(());
    release.join().unwrap();
    eprintln!(
        "account startup: open={opened:?}, healthy_online={healthy_online:?}, shutdown={shutdown:?}, slow_session_unverified={inaccessible}"
    );
    assert!(inaccessible);
    assert!(shutdown < Duration::from_secs(10));
    assert!(healthy_online < Duration::from_secs(10));
    other.finish()?;
    f.finish()
}

#[test]
fn a_stalled_keyring_read_keeps_private_data_closed_and_drains_on_shutdown() -> Result {
    use papo_sdk::secret::test_store::{Behavior, Operation};

    let mut f = Fixture::new(Config::default())?;
    let account = f.run(add(&f.client().handle(), &f.server().base_url(), "locked"))??;
    f.close_client()?;
    f.config.credential_timeout = Duration::from_secs(30);
    let reads = f.store.calls(Operation::Read);
    f.store.push(Operation::Read, Behavior::Stall);
    let started = Instant::now();
    f.reopen_local()?;
    f.run(async {
        while f.store.calls(Operation::Read) == reads {
            tokio::task::yield_now().await;
        }
    })?;
    let handle = f.client().handle();
    assert_eq!(
        handle.account_auth(account)?.state(),
        papo_sdk::AuthState::Restoring
    );
    assert!(matches!(
        handle.session(account),
        Err(papo_sdk::ClientError::Unverified)
    ));
    f.close_client()?;
    assert!(started.elapsed() < Duration::from_secs(10));
    f.finish()
}

#[test]
fn a_transient_credential_initialization_failure_retries_without_a_network_hint() -> Result {
    use papo_sdk::secret::{
        SecretStoreError,
        test_store::{Behavior, Operation},
    };

    let mut f = Fixture::new(Config::default())?;
    let account = f.run(add(
        &f.client().handle(),
        &f.server().base_url(),
        "transient",
    ))??;
    f.close_client()?;
    f.store.push(
        Operation::Read,
        Behavior::Fail(SecretStoreError::Unavailable),
    );
    f.reopen_local()?;
    f.run(async {
        let session = f.client().handle().wait_for_session(account).await?;
        online(&session).await?;
        assert_eq!(session.auth().state(), papo_sdk::AuthState::Ready);
        assert_eq!(f.server().refresh_requests().await, 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

/// Reopens one registered account with its previously valid whoami response captured by
/// the server. Only the auth handle is available while that response is held.
fn pending() -> Result<(Fixture, AccountId, papo_test_server::RestHold)> {
    let mut f = Fixture::new(Config::default())?;
    let account = f.run(add(
        &f.client().handle(),
        &f.server().base_url(),
        "returning",
    ))??;
    let mut held = f.run(f.server().hold_next_rest("GET", "/auth/whoami"))??;
    f.close_client()?;
    f.reopen_local()?;
    f.run(held.wait_started())??;
    let client = f.client().handle();
    assert_eq!(
        client.account_auth(account)?.state(),
        papo_sdk::AuthState::Restoring
    );
    assert!(matches!(
        client.session(account),
        Err(papo_sdk::ClientError::Unverified)
    ));
    Ok((f, account, held))
}

#[test]
fn removal_during_verification_retires_the_shell_and_the_captured_result() -> Result {
    let (mut f, account, held) = pending()?;
    f.run(async {
        let client = f.client().handle();
        let obsolete = client.account_auth(account)?;
        client.remove_account(account).await?;
        held.release();
        assert!(client.account_auth(account).is_err());
        assert!(client.session(account).is_err());
        assert_eq!(obsolete.state(), papo_sdk::AuthState::SignedOut);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.reopen()?;
    assert!(f.client().handle().session(account).is_err());
    f.finish()
}

#[test]
fn reauthentication_during_verification_supersedes_the_captured_identity() -> Result {
    let (mut f, account, held) = pending()?;
    f.run(async {
        let client = f.client().handle();
        let old = client.account_auth(account)?;
        let waiting = client.wait_for_session(account);
        tokio::pin!(waiting);
        tokio::select! {
            biased;
            _ = &mut waiting => panic!("the held verification is still pending"),
            () = std::future::ready(()) => {}
        }
        let replacement = login(&old, "returning").await?;
        assert!(matches!(waiting.await, Err(papo_sdk::ClientError::Closed)));
        assert_eq!(replacement.account(), account);
        held.release();
        online(&replacement).await?;
        let current = client.session(account)?;
        assert_eq!(current.generation(), replacement.generation());
        assert!(matches!(
            old.connected_devices().await,
            Err(papo_sdk::ClientError::Closed)
        ));
        current.auth().connected_devices().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.reopen()?;
    let restored = f.client().handle().session(account)?;
    f.run(online(&restored))??;
    f.finish()
}

#[test]
fn abandoned_sign_in_cleanup_rechecks_committed_accounts_before_removal() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let client = f.client().handle();
        let id = client
            .add_server(&f.server().base_url(), UnixMicros(0))
            .await?
            .id;
        let initial = client.subscribe_registry().borrow().clone();
        assert_eq!(initial.accounts.len(), 0);
        let auth = client.auth(id)?;
        register(&auth, "signed-in").await?;
        let session = login(&auth, "signed-in").await?;
        assert!(!client.remove_server_if_empty(id).await?);
        online(&session).await?;
        client.remove_account(session.account()).await?;
        assert!(client.remove_server_if_empty(id).await?);
        assert_eq!(client.subscribe_registry().borrow().servers.len(), 0);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_network_hint_retries_an_offline_cold_account_without_exposing_a_private_session() -> Result {
    let mut f = Fixture::new(Config::default())?;
    let account = f.run(add(&f.client().handle(), &f.server().base_url(), "offline"))??;
    f.run(f.server().fail_next_rest("GET", "/auth/whoami", 503))??;
    f.config.backoff = papo_sdk::Backoff {
        initial: Duration::from_secs(60),
        maximum: Duration::from_secs(60),
    };
    f.reopen()?;
    f.run(async {
        let handle = f.client().handle();
        assert_eq!(
            handle.account_auth(account)?.state(),
            papo_sdk::AuthState::NeedsServer
        );
        assert!(matches!(
            handle.session(account),
            Err(papo_sdk::ClientError::Unverified)
        ));
        handle.reconnect_account(account)?;
        let session = handle.wait_for_session(account).await?;
        online(&session).await?;
        session.auth().connected_devices().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn cold_background_and_push_wait_within_their_deadlines_for_private_admission() -> Result {
    let (f, account, held) = pending()?;
    f.run(async {
        let client = f.client().handle();
        let deadline = tokio::time::Instant::now() + Duration::from_millis(100);
        let (background, push) = tokio::join!(
            client.background_sync(deadline),
            client.push_wake(account, deadline)
        );
        for report in [background?, push?] {
            assert_eq!(report.accounts.len(), 1);
            assert_eq!(report.accounts[0].account, account);
            assert_eq!(
                report.accounts[0].outcome,
                papo_sdk::BackgroundOutcome::Interrupted
            );
            assert_eq!(report.deliveries.len(), 0);
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let wake = client.push_wake(account, deadline);
        tokio::pin!(wake);
        tokio::select! {
            biased;
            _ = &mut wake => panic!("the held verification is still pending"),
            () = std::future::ready(()) => {}
        }
        held.release();
        assert_eq!(
            wake.await?.accounts[0].outcome,
            papo_sdk::BackgroundOutcome::Complete
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
