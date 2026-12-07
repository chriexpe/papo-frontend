//! A public SDK call owns the real native graph across an in-place credential renewal.
use super::{Devices, Endpoint, SYNTHETIC};
use crate::{Result, backend_room, camera_proof::live, tone};
use gstreamer::{self as gst, prelude::*};
use papo_api::{CredentialSnapshot, wire::LoginRequest};
use papo_call::{GstreamerMediaFactory, ReceiveSlots, synthetic_frame_number};
use papo_sdk::{
    AudioProcessing, AuthState, CallHandle, CallPhase, CallSettings, CaptureState, Client,
    ClientConfig, ConnectionState, DataRoot, Session, UnixMicros, Uuid, VideoKind,
    secret::{
        SecretKey,
        test_store::{Behavior, Operation, ScriptedSecretStore},
    },
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};
use tokio::time::Instant;

const TONE: f64 = 520.0;

/// Only the SDK's credential scheduler reads this wall clock. GStreamer and the
/// Go backend keep real time, as do the SDK's REST and native resource deadlines.
struct RenewalClock {
    now: tokio::sync::watch::Sender<SystemTime>,
    scheduled: Mutex<Option<SystemTime>>,
}

impl RenewalClock {
    fn new() -> Self {
        Self {
            now: tokio::sync::watch::channel(SystemTime::now()).0,
            scheduled: Mutex::new(None),
        }
    }

    fn pass_scheduled_deadline(&self, stored: &CredentialSnapshot) -> Result {
        let scheduled = self
            .scheduled
            .lock()
            .unwrap()
            .ok_or("scheduler has no live deadline")?;
        let expiry = stored.session_expiry().ok_or("no server token expiry")?;
        // Include the second rounding used by cookie claims. This is an early
        // refresh: the Go server still regards the original cookie as valid.
        let due = scheduled + Duration::from_mins(1);
        assert!(SystemTime::now() < scheduled && due < expiry.expires_at);
        self.now.send_replace(due);
        Ok(())
    }
}

impl papo_sdk::WallClock for RenewalClock {
    fn now(&self) -> SystemTime {
        *self.now.borrow()
    }

    fn sleep_until(&self, deadline: SystemTime) -> papo_sdk::WallSleep<'_> {
        *self.scheduled.lock().unwrap() = Some(deadline);
        let mut clock = self.now.subscribe();
        Box::pin(async move {
            drop(clock.wait_for(|now| *now >= deadline).await);
        })
    }
}

#[derive(Clone, Copy)]
enum Trigger<'a> {
    Explicit,
    Scheduled(&'a RenewalClock),
}

impl Trigger<'_> {
    fn name(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Scheduled(_) => "scheduled",
        }
    }
}

#[derive(Default)]
struct Sources {
    microphones: Arc<Mutex<Vec<gst::Element>>>,
    cameras: Arc<AtomicUsize>,
    camera: Arc<Mutex<Option<gst::Element>>>,
}

impl Sources {
    fn verify(&self, state: gst::State) {
        let microphones = self.microphones.lock().unwrap();
        assert_eq!(
            microphones.len(),
            1,
            "one native microphone source over the call"
        );
        assert_eq!(microphones[0].current_state(), state);
        assert_eq!(self.cameras.load(Ordering::Acquire), 1);
        assert_eq!(
            self.camera
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .current_state(),
            state
        );
    }
}

#[test]
#[ignore = "requires isolated pinned Go/PostgreSQL and GStreamer; use --credential-continuity"]
fn negotiated_call_survives_public_credential_refresh() -> Result {
    let address = std::env::var("PAPO_CALL_PROOF_ADDRESS")?;
    let password = std::env::var("PAPO_PROOF_PASSWORD")?;
    let directory = tempfile::tempdir()?;
    let store = Arc::new(ScriptedSecretStore::default());
    let sources = Sources::default();
    let clock = Arc::new(RenewalClock::new());
    let devices = Arc::new(Devices {
        tone_hz: TONE,
        pattern: SYNTHETIC,
        pcm: tokio::sync::mpsc::channel(1).0,
        microphones: Some(sources.microphones.clone()),
        cameras_opened: sources.cameras.clone(),
        camera: sources.camera.clone(),
    });
    let mut client = Client::open(
        DataRoot::new(directory.path()),
        store.clone(),
        ClientConfig {
            clock: clock.clone(),
            insecure_loopback: true,
            media_engine: Some(Arc::new(GstreamerMediaFactory::new(
                devices,
                ReceiveSlots::default(),
            ))),
            ..ClientConfig::default()
        },
    )?;
    let result = client.block_on(async {
        tokio::time::timeout(
            Duration::from_secs(45),
            exercise(&client, &store, &sources, &clock, &address, &password),
        )
        .await
    });
    let stop = client.shutdown()?;
    result???;
    sources.verify(gst::State::Null);
    println!("Original microphone and camera sources both reached NULL");
    assert!(stop.reads_drained && stop.state.finished && stop.shared.finished);
    Ok(())
}

async fn exercise(
    client: &Client,
    store: &ScriptedSecretStore,
    sources: &Sources,
    clock: &RenewalClock,
    address: &str,
    password: &str,
) -> Result {
    let (_, raw_peer, owner, channel) = backend_room(address, password).await?;

    let server = client.handle().add_server(address, UnixMicros(0)).await?.id;
    let session = client
        .handle()
        .auth(server)?
        .login(
            LoginRequest {
                username: "publisher".into(),
                password: password.into(),
            },
            UnixMicros(0),
        )
        .await?;
    assert_eq!(session.account().user(), owner);
    let mut resources = session.subscribe_resources();
    let channel_id = channel.parse()?;
    drop(
        resources
            .wait_for(|image| image.channels.get(channel_id).is_some())
            .await?,
    );
    let mut connection = session.subscribe_connection();
    drop(
        connection
            .wait_for(|s| s.state == ConnectionState::Online)
            .await?,
    );

    let generation = session.generation();
    let call = session.calls().join(
        channel_id,
        CallSettings {
            processing: AudioProcessing::OFF,
            // A steady reference tone is intentionally outside the speech detector's domain.
            input: papo_sdk::InputSettings {
                automatic_sensitivity: false,
                sensitivity_dbov: -72,
                ..Default::default()
            },
            ..CallSettings::default()
        },
    )?;
    let mut peer = Endpoint::join(&raw_peer, &channel, 760.0, "green").await?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !peer.connected || call.snapshot().phase != CallPhase::Connected {
        if Instant::now() >= deadline {
            return Err(format!(
                "Negotiation deadline: SDK {:?}, receiver connected {}",
                call.snapshot().phase,
                peer.connected
            )
            .into());
        }
        if let CallPhase::Ended(reason) = call.snapshot().phase {
            return Err(format!("SDK call ended before negotiation: {reason:?}").into());
        }
        pump(&mut peer).await?;
    }

    let releases = start_sources(&call, &mut peer, owner).await?;
    let original = call.snapshot();
    assert!(original.peer_id.is_some());
    assert_eq!(
        original.video_codec,
        Some(papo_sdk::VideoCodec::from_wire(&std::env::var(
            "PAPO_CALL_PROOF_CODEC"
        )?))
    );
    for trigger in [Trigger::Explicit, Trigger::Scheduled(clock)] {
        measure_rotation(client, &session, store, &mut peer, owner, trigger).await?;
    }
    assert_eq!(session.auth().state(), AuthState::Ready);
    assert_eq!(session.generation(), generation);
    assert_eq!(connection.borrow().state, ConnectionState::Online);
    let current = client.handle().session(session.account())?;
    assert_eq!(current.generation(), generation);
    let active = current
        .calls()
        .active()
        .ok_or("lost original call")?
        .snapshot();
    assert_eq!(
        (
            active.account,
            active.generation,
            active.attempt,
            active.peer_id,
            active.phase
        ),
        (
            original.account,
            generation,
            original.attempt,
            original.peer_id,
            CallPhase::Connected
        )
    );
    assert_eq!(
        (active.mic_capture, active.camera_capture),
        (CaptureState::Active, CaptureState::Active)
    );
    sources.verify(gst::State::Playing);
    assert_eq!(releases.load(Ordering::Acquire), 0);
    call.leave();
    peer.leave().await?;
    while releases.load(Ordering::Acquire) == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(releases.load(Ordering::Acquire), 1);
    println!(
        "Same negotiated account generation, attempt and peer; one camera open, one final screen release"
    );
    Ok(())
}

async fn start_sources(
    call: &CallHandle,
    peer: &mut Endpoint,
    owner: Uuid,
) -> Result<Arc<AtomicUsize>> {
    let releases = Arc::new(AtomicUsize::new(0));
    call.set_muted(false)?;
    call.set_camera(true)?;
    call.start_screen_share(crate::screen_backend_proof::screen(&releases))?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while peer.cameras_on.get(&owner) != Some(&true) || peer.screens_on.get(&owner) != Some(&true) {
        if Instant::now() > deadline {
            let snapshot = call.snapshot();
            return Err(format!(
                "Missing publication announcement: camera {:?}, screen {:?}, phase {:?}, warnings {:?}",
                peer.cameras_on.get(&owner), peer.screens_on.get(&owner),
                snapshot.phase, snapshot.warnings,
            ).into());
        }
        pump(peer).await?;
    }
    let mut warm = Samples::default();
    let mut next_interest = Instant::now();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !warm.ready() {
        if Instant::now() > deadline {
            return Err(format!(
                "Initial media deadline: {} tone blocks, {} camera and {} screen frames",
                warm.pcm,
                warm.camera.len(),
                warm.screen.len(),
            )
            .into());
        }
        if Instant::now() >= next_interest {
            for kind in [VideoKind::Camera, VideoKind::Screen] {
                peer.interest(owner, kind, true).await?;
            }
            next_interest = Instant::now() + Duration::from_millis(400);
        }
        warm.record(peer, owner).await?;
    }
    Ok(releases)
}

async fn measure_rotation(
    client: &Client,
    session: &Session,
    store: &ScriptedSecretStore,
    peer: &mut Endpoint,
    owner: Uuid,
    trigger: Trigger<'_>,
) -> Result {
    let registry = client.handle().subscribe_registry();
    let key = SecretKey::new(
        session.account(),
        registry
            .borrow()
            .accounts
            .iter()
            .find(|row| row.id == session.account())
            .ok_or("stored account missing")?
            .credential_generation,
    );
    let credential = || -> Result<CredentialSnapshot> {
        Ok(CredentialSnapshot::import(
            store.snapshot(key).ok_or("credential missing")?.expose(),
        )?)
    };
    let prior = credential()?;
    let before = Samples::window(peer, owner).await?;
    let writes = store.calls(Operation::Write);
    store.push(
        Operation::Write,
        Behavior::Delay(Duration::from_millis(2200)),
    );
    let explicit = match trigger {
        Trigger::Explicit => {
            let rotating = session.clone();
            Some(tokio::spawn(async move { rotating.auth().refresh().await }))
        }
        Trigger::Scheduled(clock) => {
            clock.pass_scheduled_deadline(&prior)?;
            None
        }
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while store.calls(Operation::Write) == writes {
        if Instant::now() >= deadline
            || explicit
                .as_ref()
                .is_some_and(tokio::task::JoinHandle::is_finished)
        {
            return Err(format!(
                "{} renewal did not reach credential storage",
                trigger.name()
            )
            .into());
        }
        pump(peer).await?;
    }
    let during = Samples::window(peer, owner).await?;
    assert!(
        credential()?.same_session(&prior),
        "media was measured during the outstanding write"
    );
    if let Some(task) = explicit {
        task.await??;
    }
    // For the automatic case, wait until the scheduler itself submits the new
    // cookie before any new REST operation can ask the owner for a credential.
    while credential()?.same_session(&prior) {
        if Instant::now() >= deadline {
            return Err(format!("{} renewal did not settle", trigger.name()).into());
        }
        pump(peer).await?;
    }
    session.auth().connected_devices().await?;
    assert_eq!(store.calls(Operation::Write), writes + 1);
    let after = Samples::window(peer, owner).await?;
    for (label, span) in [("before", &before), ("during", &during), ("after", &after)] {
        span.verify(&format!("{} {label}", trigger.name()))?;
    }
    for frames in [
        &[&before.camera, &during.camera, &after.camera],
        &[&before.screen, &during.screen, &after.screen],
    ] {
        let numbers: Vec<_> = frames
            .iter()
            .flat_map(|window| window.iter().copied())
            .collect();
        live(&numbers, 3, "one continuous stamped source across renewal")?;
    }
    Ok(())
}

async fn pump(peer: &mut Endpoint) -> Result {
    tokio::select! {
        input = peer.input() => peer.handle(input?).await?,
        () = tokio::time::sleep(Duration::from_millis(8)) => {}
    }
    Ok(())
}

#[derive(Default)]
struct Samples {
    pcm: usize,
    camera: Vec<u16>,
    screen: Vec<u16>,
}

impl Samples {
    fn ready(&self) -> bool {
        self.pcm >= 5 && self.camera.len() >= 3 && self.screen.len() >= 3
    }

    async fn record(&mut self, peer: &mut Endpoint, owner: Uuid) -> Result {
        pump(peer).await?;
        while let Ok(samples) = peer.pcm.try_recv() {
            self.pcm += usize::from(tone(&samples, TONE) > 100.);
        }
        for (kind, numbers) in [
            (VideoKind::Camera, &mut self.camera),
            (VideoKind::Screen, &mut self.screen),
        ] {
            if let Some(frame) = peer.video.get(&(owner, kind)).and_then(|sink| sink.take()) {
                numbers.push(
                    frame
                        .with_planes(synthetic_frame_number)?
                        .ok_or("unstamped peer frame")?,
                );
            }
        }
        Ok(())
    }

    async fn window(peer: &mut Endpoint, owner: Uuid) -> Result<Self> {
        // Discard data already delivered before this observation interval.
        while peer.pcm.try_recv().is_ok() {}
        for kind in [VideoKind::Camera, VideoKind::Screen] {
            let _ = peer.video.get(&(owner, kind)).and_then(|dst| dst.take());
        }
        let end = Instant::now() + Duration::from_secs(1);
        let mut samples = Self::default();
        while Instant::now() < end {
            samples.record(peer, owner).await?;
        }
        Ok(samples)
    }

    fn verify(&self, label: &str) -> Result {
        println!(
            "{label}: peer decoded {} publisher tone blocks, {} stamped camera and {} stamped screen frames",
            self.pcm,
            self.camera.len(),
            self.screen.len()
        );
        if self.pcm < 5 {
            return Err(format!("{label}: missing remote publisher tone").into());
        }
        live(&self.camera, 5, label)?;
        live(&self.screen, 3, label)
    }
}
