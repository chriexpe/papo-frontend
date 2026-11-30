//! Public-API loopback tests for `ClientCallService` (the client's one call across accounts) and
//! the live voice capability in `CallService`'s view.

use futures_util::{Stream, StreamExt};
use papo_sdk::{
    Backoff, CallConfig, CallEndReason, CallEnding, CallSettings, Client, ClientConfig,
    ConnectionState, DataRoot, FakeMediaFactory, FakeStartBehavior, LoginRequest, MediaStartError,
    RegisterRequest, Session, UnixMicros, Uuid, secret::test_store::ScriptedSecretStore,
};
use papo_sdk_ui::{CallService, ClientCall, ClientCallService, VoiceCapability};
use papo_test_server::{Config, TestServer};
use std::{error::Error, sync::Arc, time::Duration};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const PASSWORD: &str = "A!abcdefghijklmnop";

struct NoJitter;
impl papo_sdk::Jitter for NoJitter {
    fn sample(&self, _: Duration) -> Duration {
        Duration::ZERO
    }
}

/// Signs a new user in, gives them the voice role and waits until they are online.
async fn speaker(
    client: &Client,
    server: &TestServer,
    server_id: papo_sdk::ServerId,
    name: &str,
    role: Uuid,
) -> Result<Session> {
    let auth = client.handle().auth(server_id)?;
    auth.register(RegisterRequest {
        username: name.into(),
        password: PASSWORD.into(),
    })
    .await?;
    let session = auth
        .login(
            LoginRequest {
                username: name.into(),
                password: PASSWORD.into(),
            },
            UnixMicros(0),
        )
        .await?;
    server
        .set_voice_member_profile(
            &session.account().user().to_string(),
            name,
            None,
            None,
            &[(&role.to_string(), "speaker")],
        )
        .await?;
    let mut connection = session.subscribe_connection();
    while connection.borrow_and_update().state != ConnectionState::Online {
        connection.changed().await?;
    }
    Ok(session)
}

/// The next item satisfying `wanted`, failing after a few seconds instead of hanging.
async fn next_matching<T>(
    stream: &mut (impl Stream<Item = T> + Unpin),
    mut wanted: impl FnMut(&T) -> bool,
) -> Result<T> {
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(item) = stream.next().await {
            if wanted(&item) {
                return Ok(item);
            }
        }
        Err("stream ended".into())
    })
    .await?
}

fn open(
    media: FakeMediaFactory,
) -> Result<(
    tokio::runtime::Runtime,
    TestServer,
    Client,
    tempfile::TempDir,
)> {
    let server_rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let server = server_rt.block_on(TestServer::start(Config::default()))?;
    let profile = tempfile::tempdir()?;
    let config = ClientConfig {
        insecure_loopback: true,
        jitter: Arc::new(NoJitter),
        backoff: Backoff {
            initial: Duration::from_millis(50),
            maximum: Duration::from_millis(100),
        },
        call: CallConfig::default(),
        media_engine: Some(Arc::new(media)),
        ..ClientConfig::default()
    };
    let client = Client::open(
        DataRoot::new(profile.path()),
        Arc::new(ScriptedSecretStore::default()),
        config,
    )?;
    Ok((server_rt, server, client, profile))
}

fn close(server_rt: tokio::runtime::Runtime, server: TestServer, mut client: Client) -> Result {
    client.shutdown()?;
    server_rt.block_on(server.shutdown())?;
    server_rt.shutdown_timeout(Duration::from_secs(3));
    Ok(())
}

#[test]
fn the_client_call_follows_the_one_call_across_accounts_and_says_how_it_ended() -> Result {
    let (server_rt, server, client, _profile) = open(FakeMediaFactory::new())?;
    client.block_on(async {
        let role = Uuid::from_u128(701);
        server.set_voice_role(&role.to_string(), "speaker").await;
        let channel_id = server.create_voice_channel("lounge").await?.id.ok_or("ch")?;
        server
            .set_voice_channel_overwrites(&channel_id, vec![(&role.to_string(), true, true)])
            .await?;
        let channel: Uuid = channel_id.parse()?;
        let server_id = client
            .handle()
            .add_server(&server.base_url(), UnixMicros(0))
            .await?
            .id;
        let first = speaker(&client, &server, server_id, "first-speaker", role).await?;
        let second = speaker(&client, &server, server_id, "second-speaker", role).await?;

        let service = ClientCallService::new(client.handle());
        let mut subscription = service.subscribe();
        assert_eq!(subscription.snapshot, None);

        let call = first.calls().join(channel, CallSettings::default())?;
        let active = next_matching(&mut subscription.stream, |view| {
            matches!(view, Some(ClientCall::Active(active)) if active.attempt == call.attempt())
        })
        .await?;
        let Some(ClientCall::Active(active)) = active else {
            unreachable!()
        };
        assert_eq!(active.account, first.account());
        assert_eq!(active.channel, channel);

        // Moving the call to the other account shows the next call, never the switch as an ending.
        let moved = client
            .handle()
            .switch_call(second.account(), channel, CallSettings::default())
            .await?;
        let next = next_matching(&mut subscription.stream, |view| {
            matches!(view, Some(ClientCall::Ended(_)))
                || matches!(view, Some(ClientCall::Active(active)) if active.attempt == moved.attempt())
        })
        .await?;
        let Some(ClientCall::Active(active)) = next else {
            panic!("a switch surfaced as an ending: {next:?}");
        };
        assert_eq!(active.account, second.account());

        moved.leave();
        let ended = next_matching(&mut subscription.stream, |view| {
            matches!(view, Some(ClientCall::Ended(_)))
        })
        .await?;
        assert_eq!(
            ended,
            Some(ClientCall::Ended(CallEnding {
                account: second.account(),
                attempt: moved.attempt(),
                channel,
                reason: CallEndReason::LocalLeave,
            }))
        );

        // A new call replaces the ending.
        let again = second.calls().join(channel, CallSettings::default())?;
        next_matching(&mut subscription.stream, |view| {
            matches!(view, Some(ClientCall::Active(active)) if active.attempt == again.attempt())
        })
        .await?;
        again.leave();
        Ok::<_, Box<dyn Error>>(())
    })??;
    close(server_rt, server, client)
}

#[test]
fn voice_access_in_the_call_view_follows_the_admitted_permissions() -> Result {
    let (server_rt, server, client, _profile) = open(FakeMediaFactory::new())?;
    client.block_on(async {
        let role = Uuid::from_u128(702);
        server.set_voice_role(&role.to_string(), "speaker").await;
        let channel_id = server.create_voice_channel("stage").await?.id.ok_or("ch")?;
        server
            .set_voice_channel_overwrites(&channel_id, vec![(&role.to_string(), true, true)])
            .await?;
        let channel: Uuid = channel_id.parse()?;
        let text: Uuid = server
            .create_channel("general")
            .await?
            .id
            .ok_or("text")?
            .parse()?;
        let server_id = client
            .handle()
            .add_server(&server.base_url(), UnixMicros(0))
            .await?
            .id;
        let session = speaker(&client, &server, server_id, "listener", role).await?;

        let mut subscription = CallService::new(session).subscribe();
        let view = if subscription.snapshot.voice_access.get(&channel)
            == Some(&VoiceCapability::Allowed)
        {
            subscription.snapshot
        } else {
            next_matching(&mut subscription.stream, |view| {
                view.voice_access.get(&channel) == Some(&VoiceCapability::Allowed)
            })
            .await?
        };
        assert!(
            !view.voice_access.contains_key(&text),
            "text channels are not listed"
        );

        // Revoking Connect to voice reaches the view without any call or query.
        server
            .set_voice_channel_overwrites(&channel_id, vec![(&role.to_string(), true, false)])
            .await?;
        next_matching(&mut subscription.stream, |view| {
            view.voice_access.get(&channel) == Some(&VoiceCapability::Denied)
        })
        .await?;
        server
            .set_voice_channel_overwrites(&channel_id, vec![(&role.to_string(), true, true)])
            .await?;
        next_matching(&mut subscription.stream, |view| {
            view.voice_access.get(&channel) == Some(&VoiceCapability::Allowed)
        })
        .await?;
        Ok::<_, Box<dyn Error>>(())
    })??;
    close(server_rt, server, client)
}

#[test]
fn a_call_already_under_way_is_in_the_first_view_and_a_logout_ending_stays() -> Result {
    let (server_rt, server, client, _profile) = open(FakeMediaFactory::new())?;
    let stream = client.block_on(async {
        let role = Uuid::from_u128(703);
        server.set_voice_role(&role.to_string(), "speaker").await;
        let channel_id = server.create_voice_channel("den").await?.id.ok_or("ch")?;
        server
            .set_voice_channel_overwrites(&channel_id, vec![(&role.to_string(), true, true)])
            .await?;
        let channel: Uuid = channel_id.parse()?;
        let server_id = client
            .handle()
            .add_server(&server.base_url(), UnixMicros(0))
            .await?
            .id;
        let session = speaker(&client, &server, server_id, "early-speaker", role).await?;
        let service = ClientCallService::new(client.handle());
        let mut watching = service.subscribe();
        let call = session.calls().join(channel, CallSettings::default())?;
        next_matching(&mut watching.stream, |view| {
            matches!(view, Some(ClientCall::Active(active)) if active.attempt == call.attempt())
        })
        .await?;

        // A subscriber arriving now sees the call at once.
        let mut late = service.subscribe();
        assert!(
            matches!(&late.snapshot, Some(ClientCall::Active(active)) if active.attempt == call.attempt()),
            "{:?}",
            late.snapshot
        );

        // Logging out ends the call; both of its signals arrive, and the ending stays.
        session.auth().logout().await?;
        let ended = next_matching(&mut late.stream, |view| matches!(view, Some(ClientCall::Ended(_))))
            .await?;
        assert!(matches!(
            ended,
            Some(ClientCall::Ended(CallEnding {
                reason: CallEndReason::LoggedOut,
                ..
            }))
        ));
        let cleared = tokio::time::timeout(Duration::from_millis(300), late.stream.next()).await;
        assert!(cleared.is_err(), "the ending was replaced: {cleared:?}");
        Ok::<_, Box<dyn Error>>(late.stream)
    })??;

    // The stream ends with the client instead of waiting forever.
    close(server_rt, server, client)?;
    let rest = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(async {
            let mut stream = stream;
            tokio::time::timeout(Duration::from_secs(5), async {
                while stream.next().await.is_some() {}
            })
            .await
        });
    assert!(rest.is_ok(), "the stream outlived the client");
    Ok(())
}

#[test]
fn an_attempt_that_fails_before_the_subscriber_looks_still_leaves_its_ending() -> Result {
    let media = FakeMediaFactory::new();
    let (server_rt, server, client, _profile) = open(media.clone())?;
    client.block_on(async {
        let role = Uuid::from_u128(704);
        server.set_voice_role(&role.to_string(), "speaker").await;
        let channel_id = server.create_voice_channel("attic").await?.id.ok_or("ch")?;
        server
            .set_voice_channel_overwrites(&channel_id, vec![(&role.to_string(), true, true)])
            .await?;
        let channel: Uuid = channel_id.parse()?;
        let server_id = client
            .handle()
            .add_server(&server.base_url(), UnixMicros(0))
            .await?
            .id;
        let session = speaker(&client, &server, server_id, "unlucky-speaker", role).await?;

        // Subscribed, then not polled while a whole attempt comes and goes: the lease's status
        // went from no call to this attempt and back, and only the latest is ever observable.
        let mut subscription = ClientCallService::new(client.handle()).subscribe();
        assert_eq!(subscription.snapshot, None);
        media.push_start(FakeStartBehavior::Fail(MediaStartError::DeviceUnavailable));
        let call = session.calls().join(channel, CallSettings::default())?;
        let mut attempt = call.subscribe();
        while attempt.borrow_and_update().end_reason().is_none() {
            attempt.changed().await?;
        }

        let first =
            tokio::time::timeout(Duration::from_secs(5), subscription.stream.next()).await?;
        assert_eq!(
            first,
            Some(Some(ClientCall::Ended(CallEnding {
                account: session.account(),
                attempt: call.attempt(),
                channel,
                reason: CallEndReason::DeviceUnavailable,
            })))
        );
        Ok::<_, Box<dyn Error>>(())
    })??;
    close(server_rt, server, client)
}
