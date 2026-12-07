//! Proves renewal recovers what the clock and the deadline alone would not: a rotation the
//! previous run left in flight, and a token the server refuses before the client's clock
//! says it expires.

use std::time::Duration;

use papo_sdk::{AuthState, ConnectionState, Generation, Session};
use papo_test_server::Config;

use super::{
    fixture::{Result, online, wait_for},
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
