//! Loopback real-media proof. Signalling is typed and intentionally lives outside papo-call.

mod adaptation_proof;
#[cfg(feature = "rune-proof")]
mod bench_audio;
#[cfg(feature = "rune-proof")]
mod bench_profile;
#[cfg(feature = "rune-proof")]
mod bench_report;
#[cfg(feature = "rune-proof")]
mod bench_session;
mod camera_backend_proof;
mod camera_proof;
#[cfg(target_os = "linux")]
mod devices_proof;
#[cfg(target_os = "linux")]
mod echo_proof;
#[cfg(target_os = "linux")]
mod echo_room;
mod endpoint;
mod heard_tones;
#[cfg(feature = "rune-proof")]
mod message_load;
mod peer;
mod process_usage;
mod proof_mic;
mod ptt_proof;
#[cfg(feature = "rune-proof")]
mod rune_bench;
#[cfg(feature = "rune-proof")]
mod rune_proof;
mod screen_audio_proof;
mod screen_backend_proof;
mod screen_publisher;
mod screen_publisher_graph;
mod speech_proof;
mod upstream_log;
#[cfg(target_os = "linux")]
mod virtual_devices;

use endpoint::Endpoint;
use papo_api::{
    RestClient,
    wire::{CreateChannelRequest, CreateServerRequest, LoginRequest, RegisterRequest},
};
use papo_sdk::{
    AudioTarget, LocalVolumes, MediaCommand, PlaybackSettings, Uuid, VideoCodec, VideoKind,
};
use std::{
    error::Error,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const FIXTURE_CHANNEL: &str = "00000000-0000-4000-8000-000000000010";
const FIXTURE_RED: &str = "00000000-0000-4000-8000-000000000101";
const FIXTURE_GREEN: &str = "00000000-0000-4000-8000-000000000102";
const FIXTURE_BLUE: &str = "00000000-0000-4000-8000-000000000103";

async fn login(address: &str, name: &str, password: &str, register: bool) -> Result<RestClient> {
    login_at(address, name, password, register).await
}

/// Signs in to `address` (a loopback `http://` server, else the normal Secure-cookie rules) as
/// `name`, registering it first if `register`.
pub(crate) async fn login_at(
    address: &str,
    name: &str,
    password: &str,
    register: bool,
) -> Result<RestClient> {
    let rest = match RestClient::loopback(address) {
        Ok(rest) => rest,
        Err(_) => RestClient::new(address)?,
    };
    if register {
        rest.register(&RegisterRequest {
            username: name.into(),
            password: password.into(),
        })
        .await?;
    }
    rest.login(&LoginRequest {
        username: name.into(),
        password: password.into(),
    })
    .await?;
    Ok(rest)
}

fn frame_chroma(
    endpoint: &Endpoint,
    publisher: Uuid,
    kind: VideoKind,
    expected: (u8, u8),
) -> Result<bool> {
    let Some(lease) = endpoint
        .video
        .get(&(publisher, kind))
        .and_then(|dest| dest.take())
    else {
        return Ok(false);
    };
    let frame = lease.to_frame()?;
    let row = usize::try_from(frame.height_px / 4)?;
    let stride = usize::try_from(frame.strides[1])?;
    let offset = frame.offsets[1] + row * stride + 20;
    let pair = frame
        .bytes
        .get(offset..offset + 2)
        .ok_or("invalid NV12 frame layout")?;
    if pair[0].abs_diff(expected.0) > 35 || pair[1].abs_diff(expected.1) > 35 {
        return Err(format!(
            "presented frame has the wrong chroma: expected {expected:?}, found {pair:?}"
        )
        .into());
    }
    Ok(true)
}

fn tone(samples: &[i16], frequency_hz: f64) -> f64 {
    let coefficient = 2.0 * (std::f64::consts::TAU * frequency_hz / 48_000.0).cos();
    let (mut one, mut two) = (0.0, 0.0);
    for &sample in samples {
        let next = f64::from(sample) + coefficient * one - two;
        two = one;
        one = next;
    }
    (one * one + two * two - coefficient * one * two)
        .max(0.0)
        .sqrt()
        / f64::from(u32::try_from(samples.len()).unwrap_or(1))
}

async fn fixture(address: &str) -> Result {
    let rest = login(address, "fixture", "", false).await?;
    let mut client = Endpoint::join(&rest, FIXTURE_CHANNEL, 660.0, "red").await?;
    while !client.connected {
        client.step().await?;
    }
    // The call starts muted: its line sends silence, and the server's receiver reports answer
    // it as they answer speech.
    let muted_round_trip_ms = round_trip(&mut client).await?;
    client.camera_on().await?;
    client.mute(false).await?;
    let red = FIXTURE_RED.parse()?;
    let green = FIXTURE_GREEN.parse()?;
    let blue = FIXTURE_BLUE.parse()?;
    client.interest(red, VideoKind::Camera, true).await?;
    client.interest(green, VideoKind::Camera, true).await?;
    client.interest(blue, VideoKind::Screen, true).await?;
    let targets = [
        (red, VideoKind::Camera, (90, 240)),
        (green, VideoKind::Camera, (91, 81)),
        (blue, VideoKind::Screen, (240, 110)),
    ];
    let mut seen = [false; 3];
    let mut pcm_ok = false;
    while !seen.iter().all(|flag| *flag) || !pcm_ok || client.answer_count < 2 {
        tokio::select! {
            result = client.step() => result?,
            () = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
        for (index, (who, kind, pattern)) in targets.iter().enumerate() {
            seen[index] |= frame_chroma(&client, *who, *kind, *pattern)?;
        }
        while let Ok(samples) = client.pcm.try_recv() {
            pcm_ok |= tone(&samples, 440.0) > 100.0 && tone(&samples, 880.0) > 100.0;
        }
    }
    let (first_slot, first_route_id) = client.publisher_tracks[&(red, VideoKind::Camera)].clone();
    let gain = PlaybackSettings::new(160, false);
    client.lease.send(MediaCommand::SetPlayback {
        target: AudioTarget::microphone(red),
        playback: gain,
    })?;
    client.interest(red, VideoKind::Camera, false).await?;
    client.interest(blue, VideoKind::Camera, true).await?;
    while client.rejected_subscriptions == 0 {
        client.step().await?;
    }
    client.interest(blue, VideoKind::Camera, true).await?;
    loop {
        tokio::select! {
            result = client.step() => result?,
            () = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
        frame_chroma(&client, red, VideoKind::Camera, (90, 240))?;
        if frame_chroma(&client, blue, VideoKind::Camera, (202, 222))? && client.audio_revision >= 2
        {
            let (track, route_id) = &client.publisher_tracks[&(blue, VideoKind::Camera)];
            assert_eq!(track, &first_slot);
            assert!(route_id.is_some());
            assert_ne!(route_id, &first_route_id);
            break;
        }
    }
    for (settings, threshold) in [
        (PlaybackSettings::new(160, false), 1.35),
        (PlaybackSettings::new(160, true), 0.0),
    ] {
        client.lease.send(MediaCommand::SetPlayback {
            target: AudioTarget::microphone(red),
            playback: settings,
        })?;
        let mut frames = 0;
        while frames < 25 {
            tokio::select! {
                result = client.step() => result?,
                () = tokio::time::sleep(Duration::from_millis(20)) => {}
            }
            while let Ok(samples) = client.pcm.try_recv() {
                frames += 1;
                if frames >= 20 {
                    let red_power = tone(&samples, 440.0);
                    let green_power = tone(&samples, 880.0);
                    assert!(green_power > 100.0);
                    if settings.muted {
                        assert!(red_power < green_power * 0.12);
                    } else {
                        assert!(red_power > green_power * threshold);
                    }
                }
            }
        }
    }
    // Output volume scales the whole call after per-person gain; sound off keeps it.
    let full = green_level(&mut client).await?;
    client.lease.send(MediaCommand::SetVolumes {
        volumes: LocalVolumes::new(100, 50),
    })?;
    let half = green_level(&mut client).await?;
    client.lease.send(MediaCommand::SetSoundOff { off: true })?;
    client
        .lease
        .send(MediaCommand::SetSoundOff { off: false })?;
    let after_sound_off = green_level(&mut client).await?;
    let ratio = half / full;
    if !(0.4..0.6).contains(&ratio) || (after_sound_off / half - 1.0).abs() > 0.1 {
        return Err(format!(
            "output volume 50 %: tone {full:.0} → {half:.0} (×{ratio:.2}), after sound off \
             {after_sound_off:.0}"
        )
        .into());
    }
    let round_trip_ms = round_trip(&mut client).await?;
    let call_level = measure_call_level(&mut client).await?;
    client.leave().await?;
    println!(
        "Synthetic SFU: three video destinations, forced RTP slot reuse, rejected subscription, routed PCM gain and mute, output volume ×{ratio:.2} at 50 %, round trip {muted_round_trip_ms} ms muted, {round_trip_ms} ms at the end, Test microphone {call_level} dBov"
    );
    Ok(())
}

/// Test microphone with the call's microphone open reads the call's own sent level: the
/// tone at 0.3 of full scale, about 13 dB below the overload point.
async fn measure_call_level(client: &mut Endpoint) -> Result<i8> {
    let meter = Arc::new(Mutex::new(None));
    let heard = Arc::clone(&meter);
    let test = client.device_tests.test_microphone(
        papo_call::MicrophoneTestSettings {
            input_volume_percent: 100,
            processing: papo_sdk::AudioProcessing::OFF,
        },
        move |level| *heard.lock().unwrap_or_else(PoisonError::into_inner) = level,
    );
    let metering = async {
        loop {
            let level = *meter.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(level) = level.filter(|level| *level > -20) {
                return Result::Ok(level);
            }
            tokio::select! {
                result = client.step() => result?,
                () = tokio::time::sleep(Duration::from_millis(50)) => {}
            }
        }
    };
    let call_level = tokio::time::timeout(Duration::from_secs(3), metering)
        .await
        .map_err(|_| "Test microphone never read the call's level")??;
    drop(test);
    Ok(call_level)
}

/// The round trip, once the SFU's receiver reports gave one (one must answer a sender report
/// first): within 6 s, and a loopback's at most 50 ms.
async fn round_trip(client: &mut Endpoint) -> Result<u32> {
    let measuring = async {
        while client.round_trip_ms.is_none() {
            client.step().await?;
        }
        Result::Ok(())
    };
    tokio::time::timeout(Duration::from_secs(6), measuring)
        .await
        .map_err(|_| "no round trip reported")??;
    let round_trip_ms = client.round_trip_ms.unwrap_or(u32::MAX);
    if round_trip_ms > 50 {
        return Err(format!("loopback round trip {round_trip_ms} ms").into());
    }
    Ok(round_trip_ms)
}

async fn backend_room(
    address: &str,
    password: &str,
) -> Result<(RestClient, RestClient, Uuid, String)> {
    let a = login(address, "publisher", password, true).await?;
    a.create_server(&CreateServerRequest {
        name: "Call proof".into(),
        public: Some(true),
        ..Default::default()
    })
    .await?;
    let b = login(address, "receiver", password, true).await?;
    let owner: Uuid = a
        .whoami()
        .await?
        .id
        .ok_or("user identity missing")?
        .parse()?;
    let channel = a
        .create_channel(&CreateChannelRequest {
            name: "media-proof".into(),
            r#type: Some("voice".into()),
            ..Default::default()
        })
        .await?
        .id
        .ok_or("channel missing")?;
    Ok((a, b, owner, channel))
}

async fn backend(address: &str, password: &str, codec: VideoCodec) -> Result {
    let (a, b, owner, channel) = backend_room(address, password).await?;
    let mut publisher = Endpoint::join(&a, &channel, 520.0, "red").await?;
    let mut receiver = Endpoint::join(&b, &channel, 760.0, "green").await?;
    while !publisher.connected || !receiver.connected {
        drive(&mut publisher, &mut receiver).await?;
    }
    assert_eq!(publisher.codec, Some(codec));
    assert_eq!(receiver.codec, Some(codec));
    publisher.camera_on().await?;
    publisher.mute(false).await?;
    receiver.mute(false).await?;
    while publisher.answer_count < 2 {
        drive(&mut publisher, &mut receiver).await?;
    }
    let mut seen = false;
    let mut hear_publisher = false;
    let mut hear_receiver = false;
    let mut retries = 0;
    let limit = tokio::time::Instant::now() + Duration::from_secs(12);
    while !seen || !hear_publisher || !hear_receiver {
        if tokio::time::Instant::now() > limit {
            return Err(format!(
                "video={seen} hear_publisher={hear_publisher} hear_receiver={hear_receiver}; subscriptions_rejected={} routes_received={}",
                receiver.rejected_subscriptions, receiver.route_revision
            )
            .into());
        }
        if retries == 0 || retries % 50 == 0 && !seen {
            receiver.interest(owner, VideoKind::Camera, true).await?;
        }
        retries += 1;
        drive(&mut publisher, &mut receiver).await?;
        seen |= frame_chroma(&receiver, owner, VideoKind::Camera, (90, 240))?;
        while let Ok(samples) = receiver.pcm.try_recv() {
            hear_publisher |= tone(&samples, 520.0) > 100.0;
        }
        while let Ok(samples) = publisher.pcm.try_recv() {
            hear_receiver |= tone(&samples, 760.0) > 100.0;
        }
    }
    let (first_slot, first_route_id) =
        receiver.publisher_tracks[&(owner, VideoKind::Camera)].clone();
    publisher.leave().await?;
    while receiver
        .publisher_tracks
        .contains_key(&(owner, VideoKind::Camera))
    {
        receiver.step().await?;
    }

    let c = login(address, "replacement", password, true).await?;
    let replacement: Uuid = c
        .whoami()
        .await?
        .id
        .ok_or("user identity missing")?
        .parse()?;
    let mut publisher = Endpoint::join(&c, &channel, 620.0, "blue").await?;
    while !publisher.connected {
        drive(&mut publisher, &mut receiver).await?;
    }
    let previous_rejections = receiver.rejected_subscriptions;
    receiver
        .interest(replacement, VideoKind::Camera, true)
        .await?;
    while receiver.rejected_subscriptions == previous_rejections {
        drive(&mut publisher, &mut receiver).await?;
    }
    publisher.camera_on().await?;
    while publisher.answer_count < 2 {
        drive(&mut publisher, &mut receiver).await?;
    }

    let mut retry_at = tokio::time::Instant::now();
    loop {
        if tokio::time::Instant::now() >= retry_at
            && !receiver
                .publisher_tracks
                .contains_key(&(replacement, VideoKind::Camera))
        {
            receiver
                .interest(replacement, VideoKind::Camera, true)
                .await?;
            retry_at = tokio::time::Instant::now() + Duration::from_millis(500);
        }
        drive(&mut publisher, &mut receiver).await?;
        assert!(receiver.video[&(owner, VideoKind::Camera)].take().is_none());
        if frame_chroma(&receiver, replacement, VideoKind::Camera, (240, 110))? {
            let (track, route_id) = &receiver.publisher_tracks[&(replacement, VideoKind::Camera)];
            assert_eq!(track, &first_slot);
            assert!(route_id.is_some());
            assert_ne!(route_id, &first_route_id);
            break;
        }
    }
    let call_level = measure_call_level(&mut receiver).await?;
    receiver.leave().await?;
    publisher.leave().await?;
    println!(
        "Pinned backend: {codec:?} negotiated, duplex PCM, publisher churn, rejected subscription, routed slot reuse, Test microphone {call_level} dBov, and drain passed"
    );
    Ok(())
}

async fn drive(a: &mut Endpoint, b: &mut Endpoint) -> Result {
    tokio::select! {
        result = a.step() => result?,
        result = b.step() => result?,
        () = tokio::time::sleep(Duration::from_millis(20)) => {}
    }
    Ok(())
}

#[cfg(target_os = "linux")]
/// The 880 Hz tone's mean magnitude over 20 output buffers, after 10 to let a change settle.
async fn green_level(client: &mut Endpoint) -> Result<f64> {
    let (mut frames, mut total) = (0, 0.0);
    while frames < 30 {
        tokio::select! {
            result = client.step() => result?,
            () = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
        while let Ok(samples) = client.pcm.try_recv() {
            frames += 1;
            if frames > 10 {
                total += tone(&samples, 880.0);
            }
        }
    }
    Ok(total / f64::from(frames - 10))
}

async fn plateau(address: &str) -> Result {
    fn count(path: &str) -> Result<usize> {
        Ok(std::fs::read_dir(path)?.count())
    }
    let rest = login(address, "fixture", "", false).await?;
    let me = endpoint::whoami(&rest).await?;
    let mut gateway = papo_api::gateway::Gateway::connect(&rest).await?;
    let mut samples = Vec::new();
    let released = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    const CYCLES: usize = 110;
    for cycle in 0..CYCLES {
        let mut client = Endpoint::rejoin(gateway, FIXTURE_CHANNEL, 660.0, "red")
            .await?
            .known_as(me);
        while !client.connected {
            client.step().await?;
        }
        client.mute(false).await?;
        client.camera_on().await?;
        // A local preview on the same capture, left bound: the drain revokes it.
        let preview = camera_proof::preview_destination();
        client.preview(Some(&preview))?;
        while client.answer_count < 2 || preview.take().is_none() {
            tokio::select! {
                result = client.step() => result?,
                () = tokio::time::sleep(Duration::from_millis(10)) => {}
            }
        }
        // A shared screen beside the camera, introduced by the next offer; the drain lets go of
        // it.
        let counted = Arc::clone(&released);
        let screen =
            papo_call::HostScreen::synthetic(papo_call::SyntheticCamera::default(), move || {
                counted.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            });
        client.screen(Some(Arc::new(screen)))?;
        while client.answer_count < 3 {
            tokio::select! {
                result = client.step() => result?,
                () = tokio::time::sleep(Duration::from_millis(10)) => {}
            }
        }
        gateway = client.leave_open().await?;
        if cycle >= 10 {
            samples.push((count("/proc/self/task")?, count("/proc/self/fd")?));
        }
    }
    gateway.close().await?;
    let limit = tokio::time::Instant::now() + Duration::from_secs(5);
    while released.load(std::sync::atomic::Ordering::Acquire) != CYCLES {
        if tokio::time::Instant::now() > limit {
            return Err(format!(
                "{} of {CYCLES} shared screens released",
                released.load(std::sync::atomic::Ordering::Acquire)
            )
            .into());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (first_threads, first_fds) = samples[0];
    let (last_threads, last_fds) = samples[samples.len() - 1];
    let max_threads = samples
        .iter()
        .map(|sample| sample.0)
        .max()
        .ok_or("no samples")?;
    let max_fds = samples
        .iter()
        .map(|sample| sample.1)
        .max()
        .ok_or("no samples")?;
    println!(
        "100 joined, negotiated and drained leases, camera published and previewed, a screen shared and released each time: threads {first_threads} → {last_threads} (peak {max_threads}), FDs {first_fds} → {last_fds} (peak {max_fds})"
    );
    assert!(last_threads <= first_threads + 2 && last_fds <= first_fds + 2);
    assert!(max_threads <= first_threads + 6 && max_fds <= first_fds + 6);
    Ok(())
}

/// When the proof started: its log lines say how long after.
static STARTED: std::sync::LazyLock<std::time::Instant> =
    std::sync::LazyLock::new(std::time::Instant::now);

struct CodecLog;
impl log::Log for CodecLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.target().starts_with("papo_call")
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "[{:6.1}] {}",
                STARTED.elapsed().as_secs_f64(),
                record.args()
            );
        }
    }
    fn flush(&self) {}
}

#[tokio::main]
async fn main() -> Result {
    std::sync::LazyLock::force(&STARTED);
    log::set_logger(&CodecLog).map_err(|_| "logger already installed")?;
    log::set_max_level(log::LevelFilter::Info);
    #[cfg(feature = "rune-proof")]
    if std::env::var_os("PAPO_CALL_BENCH_STARVE_AUDIO").is_some() {
        return bench_audio::run_audio_starvation_self_test();
    }
    let address = std::env::var("PAPO_CALL_PROOF_ADDRESS")?;
    if std::env::var_os("PAPO_CALL_PEER").is_some() {
        return peer::run(&address).await;
    }
    #[cfg(feature = "rune-proof")]
    if std::env::var_os("PAPO_CALL_BENCH_PROFILE").is_some() {
        return rune_bench::run(address);
    }
    #[cfg(feature = "rune-proof")]
    if std::env::var_os("PAPO_CALL_PROOF_RUNE").is_some() {
        return rune_proof::run(address, std::env::var("PAPO_PROOF_PASSWORD")?);
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("PAPO_CALL_PROOF_DEVICES").is_some() {
        if std::env::var_os("PAPO_CALL_PROOF_PLATEAU").is_some() {
            let plateau = devices_proof::plateau(&address);
            return tokio::time::timeout(Duration::from_secs(300), plateau).await?;
        }
        return tokio::time::timeout(Duration::from_secs(60), devices_proof::run(&address)).await?;
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("PAPO_CALL_PROOF_ECHO").is_some() {
        return tokio::time::timeout(Duration::from_secs(120), echo_proof::run(&address)).await?;
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("PAPO_CALL_PROOF_PLATEAU").is_some() {
        return tokio::time::timeout(Duration::from_secs(150), plateau(&address)).await?;
    }
    if std::env::var_os("PAPO_CALL_PROOF_PTT").is_some() {
        return tokio::time::timeout(Duration::from_secs(120), ptt_proof::run(&address)).await?;
    }
    if std::env::var_os("PAPO_CALL_PROOF_SCREEN_AUDIO").is_some() {
        let password = std::env::var("PAPO_PROOF_PASSWORD")?;
        let run = screen_audio_proof::run(&address, &password);
        return tokio::time::timeout(Duration::from_secs(150), run).await?;
    }
    if let Ok(seconds) = std::env::var("PAPO_CALL_PROOF_ADAPT") {
        let seconds: u64 = seconds.parse()?;
        let password = std::env::var("PAPO_PROOF_PASSWORD")?;
        let run = adaptation_proof::run(&address, &password, seconds);
        return tokio::time::timeout(Duration::from_secs(seconds + 60), run).await?;
    }
    let camera = std::env::var_os("PAPO_CALL_PROOF_CAMERA").is_some();
    let screen = std::env::var_os("PAPO_CALL_PROOF_SCREEN").is_some();
    let exercise = async {
        match std::env::var("PAPO_CALL_PROOF_CODEC") {
            Ok(raw) if screen => {
                screen_backend_proof::run(
                    &address,
                    &std::env::var("PAPO_PROOF_PASSWORD")?,
                    VideoCodec::from_wire(&raw),
                )
                .await
            }
            Ok(raw) if camera => {
                camera_backend_proof::run(
                    &address,
                    &std::env::var("PAPO_PROOF_PASSWORD")?,
                    VideoCodec::from_wire(&raw),
                )
                .await
            }
            Err(_) if camera => camera_proof::fixture(&address).await,
            Ok(raw) => {
                backend(
                    &address,
                    &std::env::var("PAPO_PROOF_PASSWORD")?,
                    VideoCodec::from_wire(&raw),
                )
                .await
            }
            Err(_) => fixture(&address).await,
        }
    };
    // The camera and screen proofs turn them off and on several times.
    let limit = Duration::from_secs(if camera || screen { 120 } else { 45 });
    tokio::time::timeout(limit, exercise).await?
}
