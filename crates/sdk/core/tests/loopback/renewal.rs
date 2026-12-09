//! Proves automatic session renewal over loopback on a shared virtual clock: restoring an
//! expired but renewable session, background renewal of a live one, and what it keeps.
//! Failure, cancellation and isolation cases are in `renewal_failures`.

use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use papo_sdk::{
    AuthState, ConnectionState, ConnectionStatus, ServerId, Session, UnixMicros, WallClock,
    WallSleep, secret::SecretKey,
};
use papo_test_server::{Config, TestServer};
use tokio::sync::watch;

use super::fixture::{Fixture, Result, login, online, register};

/// The virtual clock's start, in Unix seconds.
pub(super) const START: u64 = 1_800_000_000;
pub(super) const HOUR: u64 = 60 * 60;

/// A wall clock the test moves; the test server is set to the same time.
pub(super) struct TestClock {
    now: watch::Sender<u64>,
}

impl TestClock {
    fn at(secs: u64) -> Arc<Self> {
        Arc::new(Self {
            now: watch::channel(secs).0,
        })
    }

    fn secs(&self) -> u64 {
        *self.now.borrow()
    }

    /// This clock's time `secs` from now, without moving it.
    pub(super) fn secs_after(&self, secs: u64) -> u64 {
        self.secs() + secs
    }
}

fn time(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
}

impl WallClock for TestClock {
    fn now(&self) -> SystemTime {
        time(self.secs())
    }

    fn sleep_until(&self, at: SystemTime) -> WallSleep<'_> {
        let mut now = self.now.subscribe();
        Box::pin(async move {
            while time(*now.borrow_and_update()) < at {
                if now.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        })
    }
}

/// A fixture whose client and server share a virtual clock at [`START`].
pub(super) fn clocked(server: Config) -> Result<(Fixture, Arc<TestClock>)> {
    let mut fixture = Fixture::new(server)?;
    let clock = TestClock::at(START);
    fixture.config.clock = clock.clone();
    fixture.reopen()?;
    fixture.run(fixture.server().set_clock(START))?;
    Ok((fixture, clock))
}

/// Moves both clocks forward, the server's first.
pub(super) async fn advance(server: &TestServer, clock: &TestClock, secs: u64) {
    let now = clock.secs() + secs;
    server.set_clock(now).await;
    clock.now.send_replace(now);
}

pub(super) async fn add_server(fixture: &Fixture) -> Result<ServerId> {
    Ok(fixture
        .client()
        .handle()
        .add_server(&fixture.server().base_url(), UnixMicros(0))
        .await?
        .id)
}

/// Registers and signs in `username`, and waits until it is online.
pub(super) async fn signed_in(
    fixture: &Fixture,
    server: ServerId,
    username: &str,
) -> Result<Session> {
    let auth = fixture.client().handle().auth(server)?;
    register(&auth, username).await?;
    let session = login(&auth, username).await?;
    online(&session).await?;
    Ok(session)
}

/// The stored credential bytes of `session`'s account.
pub(super) fn stored(fixture: &Fixture, session: &Session) -> Result<Option<Vec<u8>>> {
    let registry = fixture.client().handle().subscribe_registry();
    let account = registry
        .borrow()
        .accounts
        .iter()
        .find(|account| account.id == session.account())
        .cloned()
        .ok_or("account saved")?;
    Ok(fixture
        .store
        .snapshot(SecretKey::new(account.id, account.credential_generation))
        .map(|secret| secret.expose().to_vec()))
}

/// Compares stored credentials without ever printing them.
pub(super) fn same_cookie(stored: Option<&Vec<u8>>, expected: Option<&Vec<u8>>) -> bool {
    stored == expected
}

/// Polls until `done`, bounded by the fixture's run deadline.
pub(super) async fn until<F: Future<Output = bool>>(mut done: impl FnMut() -> F) {
    while !done().await {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Records every authentication state `session` publishes from now on.
pub(super) fn record_auth(session: &Session) -> Arc<std::sync::Mutex<Vec<AuthState>>> {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut states = session.auth().subscribe();
    let record = Arc::clone(&seen);
    tokio::spawn(async move {
        while states.changed().await.is_ok() {
            let state = *states.borrow_and_update();
            record.lock().unwrap().push(state);
        }
    });
    seen
}

pub(super) fn never_asked_to_sign_in(seen: &std::sync::Mutex<Vec<AuthState>>) -> bool {
    !seen.lock().unwrap().iter().any(|state| {
        matches!(
            state,
            AuthState::Expired | AuthState::SigningIn | AuthState::SignedOut
        )
    })
}

#[test]
fn an_expired_but_renewable_saved_session_restores_without_a_password() -> Result {
    let (mut fixture, clock) = clocked(Config::default())?;
    let (account, cookie) = fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "returning").await?;
        Ok::<_, Box<dyn std::error::Error>>((session.account(), stored(&fixture, &session)?))
    })??;
    let who_before = fixture.run(fixture.server().whoami_requests())?;
    let reads_before = fixture
        .store
        .calls(papo_sdk::secret::test_store::Operation::Read);
    fixture.close_client()?;
    // Two days later: the token expired a day ago; the cookie is kept for thirty.
    tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(advance(fixture.server(), &clock, 48 * HOUR));
    fixture.reopen()?;
    let renewed = fixture.run(async {
        let session = fixture.client().handle().session(account)?;
        online(&session).await?;
        assert_eq!(session.auth().state(), AuthState::Ready);
        assert_eq!(fixture.server().refresh_requests().await, 1);
        assert_eq!(fixture.server().whoami_requests().await - who_before, 1);
        // Restore reads once. Persisting the rotation reads the same protected envelope
        // again so any retained push recovery survives without a second secret owner.
        assert_eq!(
            fixture
                .store
                .calls(papo_sdk::secret::test_store::Operation::Read)
                - reads_before,
            2
        );
        let renewed = stored(&fixture, &session)?;
        assert!(
            renewed.is_some() && renewed != cookie,
            "the rotated cookie was stored"
        );
        Ok::<_, Box<dyn std::error::Error>>(renewed)
    })??;
    // The stored rotation is what the next start uses: no further refresh, and the
    // replaced cookie is never presented again (the server would revoke everything).
    fixture.reopen()?;
    fixture.run(async {
        let session = fixture.client().handle().session(account)?;
        online(&session).await?;
        advance(fixture.server(), &clock, 5 * 60).await;
        session.auth().connected_devices().await?;
        assert_eq!(fixture.server().refresh_requests().await, 1);
        assert!(same_cookie(
            stored(&fixture, &session)?.as_ref(),
            renewed.as_ref()
        ));
        assert!(!fixture.server().connection_violation("returning").await);
        assert_eq!(fixture.server().active_sessions("returning").await, 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn a_due_session_renews_in_the_background_and_keeps_its_connection() -> Result {
    let (fixture, clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "steady").await?;
        let generation = online(&session).await?;
        let before = session.auth().connected_devices().await?;
        let cookie = stored(&fixture, &session)?;
        let seen = record_auth(&session);
        // Nineteen hours in: inside the last quarter of the token's day, not yet expired.
        advance(fixture.server(), &clock, 19 * HOUR).await;
        until(|| async { fixture.server().refresh_requests().await == 1 }).await;
        until(|| async { stored(&fixture, &session).is_ok_and(|now| now != cookie) }).await;
        // The same connection carries on: generation, socket, results stamped with it.
        assert_eq!(
            *session.subscribe_connection().borrow(),
            ConnectionStatus {
                generation,
                state: ConnectionState::Online
            }
        );
        assert!(session.current(before).is_ok());
        let channel = fixture.server().create_channel("after-renewal").await?;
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
        // Past the grace minute the replaced cookie would revoke every session: the
        // generation's requests already send the new one.
        advance(fixture.server(), &clock, 5 * 60).await;
        session.auth().connected_devices().await?;
        let queue = session.outgoing();
        queue
            .enqueue(
                channel,
                papo_sdk::Uuid::from_u128(1),
                papo_sdk::OperationKind::Message(papo_sdk::OutgoingMessage {
                    content: "after renewal".into(),
                    ..Default::default()
                }),
                UnixMicros(0),
            )
            .await?;
        until(|| async { fixture.server().outgoing_request_counts().await.accepted == 1 }).await;
        assert!(!fixture.server().connection_violation("steady").await);
        assert_eq!(fixture.server().active_sessions("steady").await, 1);
        assert_eq!(session.generation(), generation);
        assert!(never_asked_to_sign_in(&seen));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn simultaneous_triggers_share_one_rotation() -> Result {
    let (fixture, clock) = clocked(Config::default())?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "crowded").await?;
        // A suspended laptop wakes a day and a half later: the token has expired, and the
        // schedule, a resume reconnect and several requests all want it renewed at once.
        advance(fixture.server(), &clock, 36 * HOUR).await;
        session.reconnect()?;
        let mut requests = tokio::task::JoinSet::new();
        for _ in 0..4 {
            let auth = session.auth();
            requests.spawn(async move { auth.connected_devices().await });
        }
        while let Some(result) = requests.join_next().await {
            result??;
        }
        online(&session).await?;
        assert_eq!(fixture.server().refresh_requests().await, 1);
        assert_eq!(session.auth().state(), AuthState::Ready);
        assert_eq!(fixture.server().active_sessions("crowded").await, 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn a_call_in_progress_survives_routine_renewal() -> Result {
    let (mut fixture, clock) = clocked(Config::default())?;
    let media = papo_sdk::FakeMediaFactory::new();
    fixture.config.media_engine = Some(Arc::new(media.clone()));
    fixture.reopen()?;
    fixture.run(async {
        let server = add_server(&fixture).await?;
        let session = signed_in(&fixture, server, "caller").await?;
        let generation = online(&session).await?;
        let channel = fixture.server().create_voice_channel("lounge").await?;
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
        let call = session
            .calls()
            .join(channel, papo_sdk::CallSettings::default())?;
        let mut phase = call.subscribe();
        while phase.borrow_and_update().phase != papo_sdk::CallPhase::Joined {
            phase.changed().await?;
        }
        advance(fixture.server(), &clock, 19 * HOUR).await;
        until(|| async { fixture.server().refresh_requests().await == 1 }).await;
        session.auth().connected_devices().await?;
        assert_eq!(call.snapshot().phase, papo_sdk::CallPhase::Joined);
        assert_eq!(session.generation(), generation);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
