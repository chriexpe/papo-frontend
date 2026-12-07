//! Simultaneous call, Settings and voice-recording admission on one exclusive GStreamer device.
#[path = "microphone_contention/host.rs"]
mod host;
#[allow(
    dead_code,
    reason = "shared negotiated-peer fixture also provides local playback workloads"
)]
mod negotiated_peer;
mod recording_host;

use host::Host;
use papo_call::{GstreamerMediaFactory, MicrophoneTest, MicrophoneTestSettings, ReceiveSlots};
use papo_sdk::{
    AudioProcessing, CallSettings, CaptureState, Client, ClientConfig, ConnectionState, DataRoot,
    DiscardReason, LocalAudio, LoginRequest, RecorderEnd, RecorderRefusal, RecordingEnd,
    RecordingError, RecordingFailure, RecordingState, RegisterRequest, Session, SinkEnding,
    UnixMicros, Uuid, VoiceRecorder, VoiceRecordingRequest,
    secret::test_store::ScriptedSecretStore,
};
use papo_test_server::{Config, TestServer, VoiceFault};
use std::sync::{
    Arc, Barrier,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const PATIENCE: Duration = Duration::from_secs(8);

async fn eventually(mut condition: impl FnMut() -> bool) -> bool {
    tokio::time::timeout(PATIENCE, async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .is_ok()
}

fn meter(factory: &GstreamerMediaFactory, heard: &Arc<AtomicUsize>) -> MicrophoneTest {
    let heard = heard.clone();
    factory.device_tests().test_microphone(
        MicrophoneTestSettings {
            input_volume_percent: 100,
            processing: AudioProcessing::OFF,
        },
        move |level| {
            if level.is_some_and(|db| (-11..=-6).contains(&db)) {
                heard.fetch_add(1, Ordering::Release);
            }
        },
    )
}

/// Every caller gets a separate OS thread and the same admission instant.
fn contest<A: Send, B: Send, C: Send>(
    a: impl FnOnce() -> A + Send,
    b: impl FnOnce() -> B + Send,
    c: impl FnOnce() -> C + Send,
) -> (A, B, C) {
    let gate = Barrier::new(3);
    std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            gate.wait();
            a()
        });
        let b = scope.spawn(|| {
            gate.wait();
            b()
        });
        let c = scope.spawn(|| {
            gate.wait();
            c()
        });
        (a.join().unwrap(), b.join().unwrap(), c.join().unwrap())
    })
}

async fn signed_in(client: &Client, server: &TestServer) -> Result<(Session, Uuid, Uuid)> {
    let handle = client.handle();
    let id = handle
        .add_server(&server.base_url(), UnixMicros(0))
        .await?
        .id;
    let auth = handle.auth(id)?;
    let username = "exclusive".to_owned();
    let password = "Aabcdefghijklmnop!".to_owned();
    auth.register(RegisterRequest {
        username: username.clone(),
        password: password.clone(),
    })
    .await?;
    let session = auth
        .login(LoginRequest { username, password }, UnixMicros(0))
        .await?;
    session
        .subscribe_connection()
        .wait_for(|s| s.state == ConnectionState::Online)
        .await?;
    let channel = server
        .create_voice_channel("room")
        .await?
        .id
        .ok_or("missing room")?
        .parse()?;
    let text = server
        .create_channel("composer")
        .await?
        .id
        .ok_or("missing text channel")?
        .parse()?;
    session
        .subscribe_resources()
        .wait_for(|r| r.channels.get(channel).is_some() && r.channels.get(text).is_some())
        .await?;
    // The loopback signalling server's canned SDP answer isn't a media peer. The native
    // source, graph ownership and actual PCM are measured locally.
    server
        .push_voice_fault(VoiceFault::DropNextVoiceAnswer)
        .await;
    Ok((session, channel, text))
}

async fn settings_reclaims(
    host: &Host,
    heard: &AtomicUsize,
    test: MicrophoneTest,
    previous: usize,
) {
    assert!(
        eventually(|| host
            .active()
            .is_some_and(|(in_call, buffers)| !in_call && buffers >= 3)
            && heard.load(Ordering::Acquire) > previous)
        .await,
        "Settings did not resume the tone: {:?}, {:?}",
        host.active(),
        host.counts()
    );
    drop(test);
    assert!(
        eventually(|| host.active().is_none()).await,
        "device still open"
    );
    let (opens, closes, collisions) = host.counts();
    assert_eq!(opens, closes);
    assert_eq!(collisions, 0);
    assert!(opens >= 2);
}

fn request() -> VoiceRecordingRequest {
    VoiceRecordingRequest {
        started_local: "2026-12-07T09:05:00".parse().unwrap(),
        max_bytes: recording_host::BUDGET,
        settings: recording_host::SETTINGS,
    }
}

#[test]
fn public_call_settings_and_voice_recorder_can_start_together() -> Result {
    papo_call::init_gstreamer()?;
    let host = Arc::new(Host::default());
    let factory = Arc::new(GstreamerMediaFactory::new(
        host.clone(),
        ReceiveSlots {
            audio: 1,
            video: 1,
            screen_audio: 0,
        },
    ));
    let profile = tempfile::tempdir()?;
    let mut client = Client::open(
        DataRoot::new(profile.path()),
        Arc::new(ScriptedSecretStore::default()),
        ClientConfig {
            insecure_loopback: true,
            media_engine: Some(factory.clone()),
            voice_recorder: Some(factory.clone()),
            ..Default::default()
        },
    )?;
    client.block_on(async {
        tokio::time::timeout(PATIENCE * 4, public_starts(&client, &host, &factory)).await
    })???;
    client.shutdown()?;
    Ok(())
}

async fn public_starts(client: &Client, host: &Host, factory: &GstreamerMediaFactory) -> Result {
    let server = TestServer::start(Config::default()).await?;
    let (session, channel, text) = signed_in(client, &server).await?;
    let heard = Arc::new(AtomicUsize::new(0));
    let (call, test, recording) = contest(
        || {
            session.calls().join(
                channel,
                CallSettings {
                    audio: LocalAudio::Live,
                    processing: AudioProcessing::OFF,
                    ..CallSettings::default()
                },
            )
        },
        || meter(factory, &heard),
        || session.outgoing().record_voice(text, request()),
    );
    let call = call?;
    match recording {
        Err(RecordingError::InCall) => {}
        Ok(recording) => {
            let mut changes = recording.subscribe();
            let terminal = changes.wait_for(RecordingState::is_over).await?;
            assert!(
                matches!(
                    &*terminal,
                    RecordingState::Failed(RecordingFailure::MicrophoneBusy)
                        | RecordingState::Discarded(DiscardReason::Empty)
                ) || matches!(&*terminal, RecordingState::Completed(done) if done.ended == RecordingEnd::MicrophoneTaken),
                "unexpected recorder outcome: {terminal:?}"
            );
        }
        Err(error) => return Err(error.into()),
    }
    // This loopback server holds the SDP answer. The negotiated test below proves PCM
    // through the call's own send line as well.
    assert!(
        eventually(|| call.snapshot().mic_capture == CaptureState::Active
            && host.active().is_some_and(|(in_call, _)| in_call))
        .await,
        "call did not acquire the microphone: {:?}, {:?}",
        host.active(),
        host.counts()
    );
    let previous = heard.load(Ordering::Acquire);
    call.leave();
    settings_reclaims(host, &heard, test, previous).await;
    server.shutdown().await?;
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum NativeSchedule {
    Simultaneous,
    RecordingFirst,
    SlowRelease,
    MuteBeforeRelease,
}

async fn negotiated(schedule: NativeSchedule) {
    use negotiated_peer::NegotiatedCall;
    use papo_sdk::{InitialMediaSettings, MediaCommand};
    papo_call::init_gstreamer().unwrap();
    let host = Arc::new(Host::default());
    let local = papo_call::LocalPlayback::new();
    let factory = GstreamerMediaFactory::new(
        host.clone(),
        ReceiveSlots {
            audio: 1,
            video: 0,
            screen_audio: 0,
        },
    )
    .with_local_playback(local.clone());
    let call = NegotiatedCall::start_with_factory(
        &factory,
        &local,
        InitialMediaSettings {
            processing: AudioProcessing::OFF,
            ..InitialMediaSettings::default()
        },
    )
    .await;
    let heard = Arc::new(AtomicUsize::new(0));
    let (sink, mut probe) = papo_sdk::recording_sink(recording_host::BUDGET);
    let recording = || factory.record(recording_host::SETTINGS, sink);
    let unmute = || {
        call.lease
            .send(MediaCommand::SetMuted { muted: false })
            .unwrap()
    };
    let (test, lease) = match schedule {
        NativeSchedule::Simultaneous => {
            let ((), test, lease) = contest(unmute, || meter(&factory, &heard), recording);
            (test, lease)
        }
        NativeSchedule::RecordingFirst
        | NativeSchedule::SlowRelease
        | NativeSchedule::MuteBeforeRelease => {
            let lease = recording().expect("a muted call leaves the device free");
            assert!(
                eventually(|| host
                    .active()
                    .is_some_and(|(call, buffers)| !call && buffers >= 5))
                .await,
                "recorder did not capture PCM"
            );
            if matches!(
                schedule,
                NativeSchedule::SlowRelease | NativeSchedule::MuteBeforeRelease
            ) {
                host.delay_next_release();
            }
            let test = meter(&factory, &heard);
            unmute();
            if matches!(schedule, NativeSchedule::MuteBeforeRelease) {
                assert!(eventually(|| host.closing_slowly()).await);
                call.lease
                    .send(MediaCommand::SetMuted { muted: true })
                    .unwrap();
            }
            (test, Ok(lease))
        }
    };
    match lease {
        Ok(lease) => {
            let (_, ending) = tokio::task::spawn_blocking(move || probe.read_to_end())
                .await
                .unwrap();
            assert!(
                matches!(
                    ending,
                    Some(SinkEnding::Finished {
                        end: RecorderEnd::MicrophoneTaken,
                        ..
                    })
                ),
                "{schedule:?}: {ending:?}"
            );
            drop(lease);
        }
        Err(RecorderRefusal::MicrophoneBusy) => {}
        Err(other) => panic!("{schedule:?}: unexpected native recorder refusal {other:?}"),
    }
    if matches!(schedule, NativeSchedule::MuteBeforeRelease) {
        // A cancelled reservation never briefly opens the call's device after the
        // incumbent releases. Only the recorder and the independently resumed meter opened.
        let before = heard.load(Ordering::Acquire);
        settings_reclaims(&host, &heard, test, before).await;
        assert_eq!(host.counts(), (2, 2, 0));
        call.end().await;
        return;
    }
    // Settings attaches to the call's send pad. Demand fresh readings after ownership flips.
    assert!(
        eventually(|| host
            .active()
            .is_some_and(|(in_call, buffers)| in_call && buffers >= 3))
        .await,
        "{schedule:?}: no call PCM, native {:?}, opens/closes/collisions {:?}",
        host.active(),
        host.counts()
    );
    let before = heard.load(Ordering::Acquire);
    assert!(
        eventually(|| heard.load(Ordering::Acquire) >= before + 3).await,
        "{schedule:?}: call send line did not deliver the known -9 dBov tone"
    );
    let before = heard.load(Ordering::Acquire);
    call.end().await;
    settings_reclaims(&host, &heard, test, before).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn negotiated_call_unmute_settings_and_recording_share_one_exclusive_microphone() {
    for schedule in [
        NativeSchedule::Simultaneous,
        NativeSchedule::RecordingFirst,
        NativeSchedule::SlowRelease,
        NativeSchedule::MuteBeforeRelease,
    ] {
        tokio::time::timeout(PATIENCE * 4, negotiated(schedule))
            .await
            .unwrap();
    }
}
