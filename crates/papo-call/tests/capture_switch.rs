//! A held GStreamer camera open must keep the client-wide SDK lease through its drain deadline.

use gst::prelude::*;
use gstreamer as gst;
use papo_call::{
    GstreamerMediaFactory, MediaDevices, ReceiveSlots, init_gstreamer, synthetic_camera,
};
use papo_sdk::{
    AuthService, CallAttemptId, CallConfig, CallEndReason, CallError, CallHandle, CallPhase,
    CallSettings, Client, ClientConfig, ConnectionState, DataRoot, IceServerConfig,
    InitialMediaSettings, LoginRequest, MediaEngineFactory, MediaReportSink, MediaStartFuture,
    RegisterRequest, Session, UnixMicros, secret::test_store::ScriptedSecretStore,
};
use papo_test_server::{Config, TestServer, VoiceFault};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

mod blocked_capture;
use blocked_capture::{BlockingSource, TestDevices};

const PATIENCE: Duration = Duration::from_secs(10);
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Starts {
    factory: GstreamerMediaFactory,
    count: AtomicUsize,
}

impl MediaEngineFactory for Starts {
    fn start(
        &self,
        attempt: CallAttemptId,
        ice: Vec<IceServerConfig>,
        settings: InitialMediaSettings,
        reports: MediaReportSink,
    ) -> MediaStartFuture {
        self.count.fetch_add(1, Ordering::Relaxed);
        self.factory.start(attempt, ice, settings, reports)
    }
}

async fn signed_in(auth: &AuthService, username: &str) -> Result<Session> {
    let password = "Aabcdefghijklmnop!";
    auth.register(RegisterRequest {
        username: username.into(),
        password: password.into(),
    })
    .await?;
    let session = auth
        .login(
            LoginRequest {
                username: username.into(),
                password: password.into(),
            },
            UnixMicros(0),
        )
        .await?;
    session
        .subscribe_connection()
        .wait_for(|status| status.state == ConnectionState::Online)
        .await?;
    Ok(session)
}

async fn joined(handle: &CallHandle) -> Result {
    let mut states = handle.subscribe();
    let ready = states
        .wait_for(|snapshot| matches!(snapshot.phase, CallPhase::Joined | CallPhase::Ended(_)))
        .await?;
    assert_eq!(ready.phase, CallPhase::Joined);
    Ok(())
}

#[test]
fn native_camera_release_gates_the_next_sdk_call() -> Result {
    let (mut blocker, camera) = BlockingSource::new();
    let released = camera.downgrade();
    let starts = Arc::new(Starts {
        factory: GstreamerMediaFactory::new(
            Arc::new(TestDevices::new(vec![camera])),
            ReceiveSlots {
                video: 1,
                audio: 1,
                screen_audio: 0,
            },
        ),
        count: AtomicUsize::new(0),
    });
    let profile = tempfile::tempdir()?;
    let mut client = Client::open(
        DataRoot::new(profile.path()),
        Arc::new(ScriptedSecretStore::default()),
        ClientConfig {
            media_engine: Some(starts.clone()),
            insecure_loopback: true,
            call: CallConfig {
                drain_timeout: Duration::from_millis(250),
                ..CallConfig::default()
            },
            ..ClientConfig::default()
        },
    )?;
    let handle = client.handle();
    client.block_on(async {
        tokio::time::timeout(PATIENCE * 3, async {
            let server = TestServer::start(Config::default()).await?;
            let id = handle
                .add_server(&server.base_url(), UnixMicros(0))
                .await?
                .id;
            let auth = handle.auth(id)?;
            let first = signed_in(&auth, "first").await?;
            let next = signed_in(&auth, "next").await?;
            let channel = server
                .create_voice_channel("room")
                .await?
                .id
                .ok_or("missing channel")?
                .parse()?;
            for session in [&first, &next] {
                session
                    .subscribe_resources()
                    .wait_for(|state| state.channels.get(channel).is_some())
                    .await?;
            }
            // The loopback SFU's canned SDP answer belongs to the signalling tests. A camera
            // opens as soon as negotiation starts, so hold the answer during this native proof.
            server
                .push_voice_fault(VoiceFault::DropNextVoiceAnswer)
                .await;
            let call = first.calls().join(
                channel,
                CallSettings {
                    camera_on: true,
                    ..CallSettings::default()
                },
            )?;
            joined(&call).await?;
            blocker.wait_blocked_in_ready_to_paused().await;
            let transfer = handle
                .switch_call(next.account(), channel, CallSettings::default())
                .await;
            assert!(matches!(transfer, Err(CallError::ReleasePending)));
            assert_eq!(
                call.snapshot().phase,
                CallPhase::Ended(CallEndReason::Switched)
            );
            assert!(matches!(
                next.calls().join(channel, CallSettings::default()),
                Err(CallError::ReleasePending)
            ));
            assert_eq!(starts.count.load(Ordering::Relaxed), 1);
            assert!(released.upgrade().is_some());

            blocker.release_latch(false);
            blocker.wait_null().await;
            server
                .push_voice_fault(VoiceFault::DropNextVoiceAnswer)
                .await;
            let second = loop {
                match handle
                    .switch_call(next.account(), channel, CallSettings::default())
                    .await
                {
                    Err(CallError::ReleasePending) => tokio::task::yield_now().await,
                    result => break result?,
                }
            };
            joined(&second).await?;
            assert!(released.upgrade().is_none());
            assert_eq!(starts.count.load(Ordering::Relaxed), 2);
            second.leave();
            server.shutdown().await?;
            Ok::<_, Box<dyn std::error::Error>>(())
        })
        .await?
    })??;
    assert!(client.shutdown()?.reads_drained);
    Ok(())
}
