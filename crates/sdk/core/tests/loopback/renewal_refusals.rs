//! Proves that a refusal met by any ordinary request, a read or a send, reaches renewal:
//! a revoked session asks to sign in again, an unexpectedly expired one is renewed, and
//! the refused request itself is never sent again.

use papo_sdk::{AuthState, OperationState, Uuid};
use papo_test_server::Config;

use super::{
    fixture::Result,
    renewal::{HOUR, add_server, clocked, signed_in, until},
    renewal_failures::{message, sent},
    renewal_recovery::{other_device, revoke_others},
};

#[test]
fn a_session_revoked_elsewhere_is_noticed_by_an_ordinary_send() -> Result {
    let (fixture, _clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "dropped").await?;
        let channel = fixture.server().create_channel("notes").await?;
        let channel = channel.id.ok_or("channel id")?.parse()?;
        let mut resources = session.subscribe_resources();
        while resources
            .borrow_and_update()
            .channels
            .get(channel)
            .is_none()
        {
            resources.changed().await?;
        }
        let device = other_device(&fixture, &session, "dropped").await?;
        revoke_others(&device).await?;
        // The socket stays up (the user still has a session); its requests are refused.
        session
            .outgoing()
            .enqueue(
                channel,
                Uuid::from_u128(1),
                message("refused"),
                papo_sdk::UnixMicros(0),
            )
            .await?;
        let mut states = session.auth().subscribe();
        while *states.borrow_and_update() != AuthState::Expired {
            states.changed().await?;
        }
        assert!(session.profiles(&[session.account().user()]).await.is_err());
        // Refused or held back, never accepted, and not resent on its own.
        let counts = fixture.server().outgoing_request_counts().await;
        assert!(counts.requests <= 1 && counts.accepted == 0);
        device.0.connected_devices().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn an_unexpected_expiry_met_by_an_ordinary_read_is_renewed_behind_it() -> Result {
    let (fixture, clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "reader").await?;
        let channel = fixture.server().create_channel("notes").await?;
        let channel = channel.id.ok_or("channel id")?.parse()?;
        // The server's clock is a day ahead: to it the token has expired.
        fixture
            .server()
            .set_clock(clock.secs_after(25 * HOUR))
            .await;
        let me = vec![session.account().user()];
        assert!(session.profiles(&me).await.is_err());
        until(|| async { fixture.server().refresh_requests().await == 1 }).await;
        // The live connection's own requests met the refusal too and reconnect; reads made
        // across that switch are superseded, not refused.
        until(|| async { session.profiles(&me).await.is_ok() }).await;
        session
            .outgoing()
            .enqueue(
                channel,
                Uuid::from_u128(1),
                message("after"),
                papo_sdk::UnixMicros(0),
            )
            .await?;
        assert_eq!(
            sent(&session, Uuid::from_u128(1)).await?,
            OperationState::Sent
        );
        assert_eq!(fixture.server().outgoing_request_counts().await.accepted, 1);
        assert_eq!(session.auth().state(), AuthState::Ready);
        assert!(!fixture.server().connection_violation("reader").await);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn call_startup_recovers_an_unexpected_ice_cookie_refusal() -> Result {
    let (mut fixture, clock) = clocked(Config::default())?;
    fixture.config.media_engine = Some(std::sync::Arc::new(papo_sdk::FakeMediaFactory::new()));
    fixture.reopen()?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "ice-recovery").await?;
        let channel = fixture
            .server()
            .create_voice_channel("voice")
            .await?
            .id
            .ok_or("channel id")?
            .parse()?;
        let mut resources = session.subscribe_resources();
        while resources
            .borrow_and_update()
            .channels
            .get(channel)
            .is_none()
        {
            resources.changed().await?;
        }
        // The established gateway is healthy, but the REST token has expired at the server.
        fixture
            .server()
            .set_clock(clock.secs_after(25 * HOUR))
            .await;
        let call = session
            .calls()
            .join(channel, papo_sdk::CallSettings::default())?;
        let mut phase = call.subscribe();
        while phase.borrow_and_update().phase != papo_sdk::CallPhase::Joined {
            phase.changed().await?;
        }
        assert_eq!(fixture.server().refresh_requests().await, 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
