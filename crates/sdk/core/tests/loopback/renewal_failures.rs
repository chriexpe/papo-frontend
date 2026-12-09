//! Proves how automatic renewal fails: a temporary failure keeps the account, a lost
//! answer never leads to reuse, a refusal asks to sign in again, logout and removal stop
//! it, accounts stay independent, and no outgoing message is sent twice.

use std::time::Duration;

use papo_sdk::{AuthState, OperationKind, OperationState, OutgoingMessage, UnixMicros, Uuid};
use papo_test_server::{Config, Failure, RestStep};

use super::{
    fixture::{Result, online},
    renewal::{
        HOUR, add_server, advance, clocked, never_asked_to_sign_in, record_auth, signed_in, stored,
        until,
    },
};

fn refresh_failure(status: u16, slug: &str) -> RestStep {
    RestStep {
        method: "POST".into(),
        path: "/auth/refresh".into(),
        delay_ms: 0,
        failure: Some(Failure {
            status,
            slug: slug.into(),
        }),
    }
}

#[test]
fn a_temporary_refresh_failure_keeps_the_account_and_is_retried() -> Result {
    let (fixture, clock) = clocked(Config {
        rest: vec![refresh_failure(503, "internal")],
        ..Config::default()
    })?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "patient").await?;
        let cookie = stored(&fixture, &session)?;
        let seen = record_auth(&session);
        advance(fixture.server(), &clock, 19 * HOUR).await;
        // The first try meets the 503; the stored cookie stays, and a retry renews it.
        until(|| async { stored(&fixture, &session).is_ok_and(|now| now != cookie) }).await;
        assert_eq!(fixture.server().refresh_requests().await, 1);
        assert_eq!(session.auth().state(), AuthState::Ready);
        assert!(never_asked_to_sign_in(&seen));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn a_lost_refresh_answer_recovers_without_presenting_the_replaced_cookie() -> Result {
    let (mut fixture, clock) = clocked(Config::default())?;
    fixture.config.request_timeout = Duration::from_millis(300);
    fixture.reopen()?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "unlucky").await?;
        let seen = record_auth(&session);
        // The server rotates but its answer never arrives: the client cannot know.
        let mut lost = fixture
            .server()
            .hold_next_rest("POST", "/auth/refresh")
            .await?;
        advance(fixture.server(), &clock, 19 * HOUR).await;
        lost.wait_started().await?;
        // The retry presents the old cookie only to refresh, which answers with the
        // current token; nothing else sees the replaced one.
        until(|| async { fixture.server().refresh_requests().await >= 2 }).await;
        online(&session).await?;
        advance(fixture.server(), &clock, 5 * 60).await;
        session.auth().connected_devices().await?;
        assert!(!fixture.server().connection_violation("unlucky").await);
        assert_eq!(fixture.server().active_sessions("unlucky").await, 1);
        assert_eq!(session.auth().state(), AuthState::Ready);
        assert!(never_asked_to_sign_in(&seen));
        lost.release();
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn a_refused_renewal_asks_to_sign_in_again_and_spares_other_accounts() -> Result {
    let (fixture, clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let banned = signed_in(&fixture, server, "banned").await?;
        let kept = signed_in(&fixture, server, "kept").await?;
        assert!(fixture.server().ban("banned").await);
        advance(fixture.server(), &clock, 19 * HOUR).await;
        let mut states = banned.auth().subscribe();
        while *states.borrow_and_update() != AuthState::Expired {
            states.changed().await?;
        }
        until(|| async { fixture.server().refresh_requests().await == 2 }).await;
        kept.auth().connected_devices().await?;
        assert_eq!(kept.auth().state(), AuthState::Ready);
        assert_eq!(fixture.server().active_sessions("kept").await, 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn two_accounts_renew_independently() -> Result {
    let (fixture, clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let first = signed_in(&fixture, server, "first").await?;
        let second = signed_in(&fixture, server, "second").await?;
        let cookies = (stored(&fixture, &first)?, stored(&fixture, &second)?);
        advance(fixture.server(), &clock, 19 * HOUR).await;
        until(|| async {
            stored(&fixture, &first).is_ok_and(|now| now != cookies.0)
                && stored(&fixture, &second).is_ok_and(|now| now != cookies.1)
        })
        .await;
        assert_eq!(fixture.server().refresh_requests().await, 2);
        advance(fixture.server(), &clock, 5 * 60).await;
        first.auth().connected_devices().await?;
        second.auth().connected_devices().await?;
        for user in ["first", "second"] {
            assert!(!fixture.server().connection_violation(user).await);
            assert_eq!(fixture.server().active_sessions(user).await, 1);
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn logout_during_a_renewal_leaves_no_credential() -> Result {
    let (fixture, clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "leaving").await?;
        let mut held = fixture
            .server()
            .hold_next_rest("POST", "/auth/refresh")
            .await?;
        advance(fixture.server(), &clock, 19 * HOUR).await;
        held.wait_started().await?;
        let auth = session.auth();
        let logout = tokio::spawn(async move { auth.logout().await });
        // Logout waits for the rotation in flight, then signs out with the newest cookie.
        tokio::time::sleep(Duration::from_millis(50)).await;
        held.release();
        logout.await??;
        assert!(session.is_closed());
        assert_eq!(session.auth().state(), AuthState::SignedOut);
        assert!(
            fixture
                .client()
                .handle()
                .session(session.account())
                .is_err()
        );
        assert!(stored(&fixture, &session)?.is_none());
        assert_eq!(fixture.server().active_sessions("leaving").await, 0);
        assert!(!fixture.server().connection_violation("leaving").await);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn removing_an_account_during_a_renewal_cannot_bring_it_back() -> Result {
    let (fixture, clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "removed").await?;
        let account = session.account();
        let generation = fixture
            .client()
            .handle()
            .subscribe_registry()
            .borrow()
            .accounts
            .iter()
            .find(|saved| saved.id == account)
            .ok_or("account saved")?
            .credential_generation;
        let mut held = fixture
            .server()
            .hold_next_rest("POST", "/auth/refresh")
            .await?;
        advance(fixture.server(), &clock, 19 * HOUR).await;
        held.wait_started().await?;
        fixture.client().handle().remove_account(account).await?;
        held.release();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let handle = fixture.client().handle();
        assert!(handle.session(account).is_err());
        assert!(
            !handle
                .subscribe_registry()
                .borrow()
                .accounts
                .iter()
                .any(|saved| saved.id == account)
        );
        assert!(
            fixture
                .store
                .snapshot(papo_sdk::secret::SecretKey::new(account, generation))
                .is_none()
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

pub(super) fn message(content: &str) -> OperationKind {
    OperationKind::Message(OutgoingMessage {
        content: content.into(),
        ..Default::default()
    })
}

pub(super) async fn sent(session: &papo_sdk::Session, id: Uuid) -> Result<OperationState> {
    let mut operations = session.outgoing().subscribe().await?;
    loop {
        let state = operations
            .borrow_and_update()
            .operations
            .iter()
            .find(|operation| operation.id == id)
            .map(|operation| operation.state);
        if let Some(
            state @ (OperationState::Sent | OperationState::Failed | OperationState::Unknown),
        ) = state
        {
            return Ok(state);
        }
        operations.changed().await?;
    }
}

#[test]
fn renewal_never_sends_an_outgoing_message_twice() -> Result {
    let (fixture, clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "writer").await?;
        let channel = fixture.server().create_channel("notes").await?;
        let channel = channel.id.ok_or("channel id")?.parse()?;
        let queue = session.outgoing();
        // A send in flight while the cookie rotates completes once, on its own request.
        let mut held = fixture.server().hold_next_rest("POST", "/messages").await?;
        queue
            .enqueue(
                channel,
                Uuid::from_u128(1),
                message("in flight"),
                UnixMicros(0),
            )
            .await?;
        held.wait_started().await?;
        session.auth().refresh().await?;
        held.release();
        assert_eq!(
            sent(&session, Uuid::from_u128(1)).await?,
            OperationState::Sent
        );
        // A send after the token expired renews first and is then sent once.
        advance(fixture.server(), &clock, 36 * HOUR).await;
        queue
            .enqueue(
                channel,
                Uuid::from_u128(2),
                message("after expiry"),
                UnixMicros(0),
            )
            .await?;
        assert_eq!(
            sent(&session, Uuid::from_u128(2)).await?,
            OperationState::Sent
        );
        let counts = fixture.server().outgoing_request_counts().await;
        assert_eq!((counts.requests, counts.accepted), (2, 2));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn reconnect_during_logout_cannot_restore_the_deleted_secret() -> Result {
    let (mut fixture, _) = clocked(Config::default())?;
    let account = fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "signing-out").await?;
        let mut held = fixture
            .server()
            .hold_next_rest("POST", "/auth/logout")
            .await?;
        let auth = session.auth();
        let logout = tokio::spawn(async move { auth.logout().await });
        held.wait_started().await?;
        // Admission revokes the original session before waiting for remote cleanup.
        // A reconnect cannot give that retired owner another credential admission.
        assert!(matches!(
            session.reconnect(),
            Err(papo_sdk::ClientError::SignedOut)
        ));
        held.release();
        logout.await??;
        assert!(session.is_closed());
        assert!(
            stored(&fixture, &session)?.is_none(),
            "logout left a restorable cookie"
        );
        Ok::<_, Box<dyn std::error::Error>>(session.account())
    })??;
    fixture.reopen()?;
    assert_eq!(
        fixture.client().handle().account_auth(account)?.state(),
        AuthState::SignedOut
    );
    assert!(matches!(
        fixture.client().handle().session(account),
        Err(papo_sdk::ClientError::Unverified)
    ));
    fixture.finish()
}

/// A long timeout for ordinary REST calls must leave room to recover a lost rotation
/// before the backend stops accepting the previous credential on ordinary requests.
#[test]
#[ignore = "holds a real refresh response through its 30 second deadline"]
fn a_long_rest_timeout_still_recovers_the_rotated_session_within_grace() -> Result {
    let (mut fixture, clock) = clocked(Config::default())?;
    fixture.config.request_timeout = Duration::from_secs(90);
    fixture.reopen()?;
    fixture.client().block_on(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "long-refresh").await?;
        let before = stored(&fixture, &session)?;
        let mut lost = fixture
            .server()
            .hold_next_rest("POST", "/auth/refresh")
            .await?;
        advance(fixture.server(), &clock, 19 * HOUR).await;
        lost.wait_started().await?;
        tokio::time::timeout(
            Duration::from_secs(45),
            until(|| async { stored(&fixture, &session).is_ok_and(|current| current != before) }),
        )
        .await?;
        assert_eq!(fixture.server().refresh_requests().await, 2);
        advance(fixture.server(), &clock, 2 * 60).await;
        session.auth().connected_devices().await?;
        assert!(!fixture.server().connection_violation("long-refresh").await);
        assert_eq!(fixture.server().active_sessions("long-refresh").await, 1);
        lost.release();
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
