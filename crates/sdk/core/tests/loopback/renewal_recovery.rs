//! Proves renewal recovers what the clock and the deadline alone would not: a rotation the
//! previous run left in flight, and a token the server refuses before the client's clock
//! says it expires.

use std::time::Duration;

use papo_api::{
    RestClient,
    wire::{DropConnectionRequest, LoginRequest},
};
use papo_sdk::{AuthState, ConnectionState, Generation, Session};
use papo_test_server::{Config, Failure, RestStep};

use super::{
    fixture::{Fixture, Result, online, password, wait_for},
    renewal::{HOUR, add_server, advance, clocked, never_asked_to_sign_in, record_auth, signed_in},
};

/// Waits until a generation newer than `before` is online.
async fn online_after(session: &Session, before: Generation) -> Result<Generation> {
    let mut status = session.subscribe_connection();
    Ok(wait_for(&mut status, |status| {
        status.state == ConnectionState::Online && status.generation.get() > before.get()
    })
    .await?
    .generation)
}

#[test]
fn a_rotation_left_in_flight_at_shutdown_is_refreshed_before_anything_else_next_start() -> Result {
    let (mut fixture, clock) = clocked(Config::default())?;
    let (account, held) = fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "interrupted").await?;
        // The server rotates; the client stops before the answer arrives.
        let mut held = fixture
            .server()
            .hold_next_rest("POST", "/auth/refresh")
            .await?;
        advance(fixture.server(), &clock, 19 * HOUR).await;
        held.wait_started().await?;
        Ok::<_, Box<dyn std::error::Error>>((session.account(), held))
    })??;
    fixture.close_client()?;
    held.release();
    // Past the grace minute: presenting the stored, replaced cookie to anything but refresh
    // would now revoke every session of the user.
    tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(advance(fixture.server(), &clock, 5 * 60));
    fixture.reopen()?;
    fixture.run(async {
        let session = fixture.client().handle().session(account)?;
        online(&session).await?;
        assert_eq!(session.auth().state(), AuthState::Ready);
        assert_eq!(fixture.server().refresh_requests().await, 2);
        session.auth().connected_devices().await?;
        assert!(!fixture.server().connection_violation("interrupted").await);
        assert_eq!(fixture.server().active_sessions("interrupted").await, 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn a_refusal_the_clock_did_not_predict_renews_instead_of_asking_to_sign_in() -> Result {
    let (fixture, clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "lagging").await?;
        let seen = record_auth(&session);
        // The server's clock runs a day ahead of this one: to the server the token expired.
        let ahead = clock.secs_after(25 * HOUR);
        fixture.server().set_clock(ahead).await;
        // A request refused for it is not resent, but the cookie is renewed behind it.
        assert!(session.auth().connected_devices().await.is_err());
        assert_eq!(session.auth().state(), AuthState::Ready);
        assert_eq!(fixture.server().refresh_requests().await, 1);
        session.auth().connected_devices().await?;
        // A reconnect admits with the renewed cookie.
        let before = session.generation();
        session.reconnect()?;
        online_after(&session, before).await?;
        assert_eq!(fixture.server().refresh_requests().await, 1);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(never_asked_to_sign_in(&seen));
        assert!(!fixture.server().connection_violation("lagging").await);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn a_refusal_at_reconnect_renews_before_the_connection_is_given_up() -> Result {
    let (fixture, clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "returning").await?;
        let seen = record_auth(&session);
        fixture
            .server()
            .set_clock(clock.secs_after(25 * HOUR))
            .await;
        let before = session.generation();
        session.reconnect()?;
        online_after(&session, before).await?;
        assert_eq!(session.auth().state(), AuthState::Ready);
        assert_eq!(fixture.server().refresh_requests().await, 1);
        assert!(never_asked_to_sign_in(&seen));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

/// Another device of `session`'s user, signed in with its own session; returns it and its
/// connection id.
pub(super) async fn other_device(
    fixture: &Fixture,
    session: &Session,
    username: &str,
) -> Result<(RestClient, String)> {
    let ids = |connections: Option<Vec<papo_api::wire::Connection>>| {
        connections
            .unwrap_or_default()
            .into_iter()
            .filter_map(|connection| connection.id)
            .collect::<Vec<_>>()
    };
    let desktop = ids(session.auth().connected_devices().await?.value.connections);
    let rest = RestClient::loopback(&fixture.server().base_url())?;
    rest.login(&LoginRequest {
        username: username.into(),
        password: password(0),
    })
    .await?;
    let own = ids(rest.connected_devices().await?.connections)
        .into_iter()
        .find(|id| !desktop.contains(id))
        .ok_or("own connection")?;
    Ok((rest, own))
}

/// Drops every connection of the other device's user but its own.
pub(super) async fn revoke_others(device: &(RestClient, String)) -> Result {
    let connections = device
        .0
        .connected_devices()
        .await?
        .connections
        .unwrap_or_default();
    for id in connections
        .into_iter()
        .filter_map(|connection| connection.id)
    {
        if id != device.1 {
            device
                .0
                .drop_connection(&DropConnectionRequest { connection_id: id })
                .await?;
        }
    }
    Ok(())
}

#[test]
fn a_retry_that_does_not_rotate_cannot_undo_a_lost_rotation() -> Result {
    let (mut fixture, clock) = clocked(Config {
        // The first refresh runs (and is held below); the retry meets a 503.
        rest: vec![
            RestStep {
                method: "POST".into(),
                path: "/auth/refresh".into(),
                delay_ms: 0,
                failure: None,
            },
            RestStep {
                method: "POST".into(),
                path: "/auth/refresh".into(),
                delay_ms: 0,
                failure: Some(Failure {
                    status: 503,
                    slug: "internal".into(),
                }),
            },
        ],
        ..Config::default()
    })?;
    fixture.config.request_timeout = Duration::from_millis(300);
    fixture.reopen()?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "composed").await?;
        let device = other_device(&fixture, &session, "composed").await?;
        let lost = fixture
            .server()
            .hold_next_rest("POST", "/auth/refresh")
            .await?;
        assert!(session.auth().refresh().await.is_err());
        lost.release();
        advance(fixture.server(), &clock, 5 * 60).await;
        online(&session).await?;
        session.auth().connected_devices().await?;
        assert!(!fixture.server().connection_violation("composed").await);
        assert_eq!(fixture.server().active_sessions("composed").await, 2);
        device.0.connected_devices().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn a_refusal_after_a_lost_rotation_stays_safe_across_restarts() -> Result {
    let (mut fixture, clock) = clocked(Config::default())?;
    let (account, held, device) = fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "revoked").await?;
        let device = other_device(&fixture, &session, "revoked").await?;
        let mut held = fixture
            .server()
            .hold_next_rest("POST", "/auth/refresh")
            .await?;
        advance(fixture.server(), &clock, 19 * HOUR).await;
        held.wait_started().await?;
        Ok::<_, Box<dyn std::error::Error>>((session.account(), held, device))
    })??;
    fixture.close_client()?;
    held.release();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    // The other device revokes the session the lost rotation created.
    runtime.block_on(revoke_others(&device))?;
    for _ in 0..2 {
        fixture.reopen()?;
        fixture.run(async {
            let auth = fixture.client().handle().account_auth(account)?;
            assert_eq!(auth.state(), AuthState::Expired);
            assert!(matches!(
                fixture.client().handle().session(account),
                Err(papo_sdk::ClientError::Unverified)
            ));

            Ok::<_, Box<dyn std::error::Error>>(())
        })??;
        fixture.close_client()?;
        // Past the grace minute: the stored cookie is a replaced token.
        runtime.block_on(advance(fixture.server(), &clock, 5 * 60));
    }
    // The other device's session survived: nothing presented the replaced cookie.
    runtime.block_on(async {
        assert!(!fixture.server().connection_violation("revoked").await);
        assert_eq!(fixture.server().active_sessions("revoked").await, 1);
        device.0.connected_devices().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })?;
    fixture.finish()
}

#[test]
fn logout_cleanup_fences_replacement_until_original_completion() -> Result {
    let (mut fixture, _) = clocked(Config::default())?;
    let account = fixture.run(async {
        let server = add_server(&fixture).await?;
        let original = signed_in(&fixture, server, "replacement").await?;
        let mut held = fixture
            .server()
            .hold_next_rest("POST", "/auth/logout")
            .await?;
        let auth = original.auth();
        let logout = tokio::spawn(async move { auth.logout().await });
        held.wait_started().await?;
        assert!(original.is_closed());
        let handle = fixture.client().handle();
        let job_id = handle
            .subscribe_registry()
            .borrow()
            .removals
            .first()
            .ok_or("pending original sign-out")?
            .id;
        let auth = handle.auth(server)?;
        assert!(matches!(
            auth.login(
                LoginRequest {
                    username: "replacement".into(),
                    password: password(0),
                },
                papo_sdk::UnixMicros(0),
            )
            .await,
            Err(papo_sdk::ClientError::RemovalPending { job_id: actual }) if actual == job_id
        ));
        held.release();
        logout.await??;
        assert!(original.is_closed());
        assert_eq!(
            handle.subscribe_registry().borrow().removals,
            [] as [papo_sdk::removal::RemovalJob; 0]
        );
        let replacement = super::fixture::login(&auth, "replacement").await?;
        online(&replacement).await?;
        replacement.auth().connected_devices().await?;
        let protected = super::renewal::stored(&fixture, &replacement)?
            .ok_or("replacement credential was not stored")?;
        assert!(matches!(
            original.auth().logout().await,
            Err(papo_sdk::ClientError::Closed)
        ));
        assert!(super::renewal::same_cookie(
            super::renewal::stored(&fixture, &replacement)?.as_ref(),
            Some(&protected)
        ));
        Ok::<_, Box<dyn std::error::Error>>(replacement.account())
    })??;
    fixture.reopen()?;
    fixture.run(async {
        online(&fixture.client().handle().session(account)?).await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn saving_an_already_rotated_cookie_verifies_and_recovers_the_account() -> Result {
    use papo_sdk::secret::{
        SecretStoreError,
        test_store::{Behavior, Operation},
    };
    let (fixture, _) = clocked(Config {
        rest: vec![RestStep {
            method: "POST".into(),
            path: "/auth/refresh".into(),
            delay_ms: 0,
            failure: Some(Failure {
                status: 403,
                slug: "banned".into(),
            }),
        }],
        ..Config::default()
    })?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "retry-store").await?;
        assert!(session.auth().refresh().await.is_err());
        assert_eq!(session.auth().state(), AuthState::Expired);
        // The refusal ends a generation. Wait for its replacement to park before testing
        // recovery, so the driver cannot contribute an unrelated identity check.
        wait_for(&mut session.subscribe_connection(), |state| {
            state.state == ConnectionState::Offline
        })
        .await?;
        let checks = fixture.server().whoami_requests().await;
        fixture.store.push(
            Operation::Write,
            Behavior::Fail(SecretStoreError::Unavailable),
        );
        assert!(session.auth().refresh().await.is_err());
        let requests = fixture.server().refresh_requests().await;
        // Ordinary admission settles an unsaved rotation once. Explicit refresh instead
        // promises a new rotation if another caller has already finished saving this one.
        // Recovering from Expired can supersede the generation of this initiating read.
        match session.auth().connected_devices().await {
            Ok(_) | Err(papo_sdk::ClientError::Superseded) => {}
            Err(error) => return Err(error.into()),
        }
        assert_eq!(session.auth().state(), AuthState::Ready);
        online(&session).await?;
        assert_eq!(fixture.server().refresh_requests().await, requests);
        assert!(fixture.server().whoami_requests().await > checks);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
