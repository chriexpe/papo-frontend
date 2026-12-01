//! Presents a real call's camera, and the publisher's own preview, through the desktop's
//! production presenter (`papo_desktop::call_video`) in a Rune window, and measures delivery:
//! frames drawn, decoder-to-drawn latency, freezes, CPU (the process and the packer thread),
//! GPU engine time and memory, and what destination replacements leave behind. Signalling
//! stays in `Endpoint`; frames are drawn only when they come (no polling).
//!
//! `PAPO_CALL_PROOF_RUNE_SECONDS` sets the measured span (default 20 s),
//! `PAPO_CALL_PROOF_RUNE_REPLACE` how many times the receiver's destination (and its presenter)
//! is replaced during it (default 0), `PAPO_CALL_PROOF_RUNE_WARM_UP` the seconds before it
//! (default 12, long enough for the sender to climb to its top size), `PAPO_CALL_PROOF_RUNE_CAMERA`
//! the publisher's camera: `synthetic-hd` (default: a moving 720p zone plate) or `synthetic`
//! (360p bars), and `PAPO_CALL_PROOF_RUNE_PLAYBACK` a clip (H.264 in Matroska) played as a message
//! video beside the call while it is measured (`message_load`).

use super::{
    Endpoint, Result, backend_room, drive,
    endpoint::{SYNTHETIC, SYNTHETIC_HD},
    message_load, process_usage,
};
use papo_call::{CpuVideoDestination, telemetry};
use papo_desktop::call_video::{CallVideo, PushedFrame};
use papo_sdk::{Uuid, VideoDestinationId, VideoKind, VideoTarget};
use rune::{App, AppHandle, AppSpec, Cx, El, SurfaceFit, col, el, row, text};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

const SETUP_TIMEOUT: Duration = Duration::from_secs(30);
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
/// A gap between two drawn frames longer than this is a freeze (§8 of the D11 plan).
const FREEZE: Duration = Duration::from_millis(500);

/// What a run does, from the environment.
struct Settings {
    span: Duration,
    warm_up: Duration,
    replacements: u64,
    camera: &'static str,
    playback: Option<PathBuf>,
}

impl Settings {
    fn read() -> Result<Settings> {
        let camera = match std::env::var("PAPO_CALL_PROOF_RUNE_CAMERA").as_deref() {
            Ok("synthetic") => SYNTHETIC,
            Ok("synthetic-hd") | Err(_) => SYNTHETIC_HD,
            Ok(other) => {
                return Err(format!("unknown PAPO_CALL_PROOF_RUNE_CAMERA: {other}").into());
            }
        };
        Ok(Settings {
            span: Duration::from_secs(env_u64("PAPO_CALL_PROOF_RUNE_SECONDS", 20)?),
            warm_up: Duration::from_secs(env_u64("PAPO_CALL_PROOF_RUNE_WARM_UP", 12)?),
            replacements: env_u64("PAPO_CALL_PROOF_RUNE_REPLACE", 0)?,
            camera,
            playback: std::env::var_os("PAPO_CALL_PROOF_RUNE_PLAYBACK").map(PathBuf::from),
        })
    }
}

pub(super) fn run(address: String, password: String) -> Result {
    let settings = Settings::read()?;
    rune::orderly_exit();
    let delivery = Arc::new(Mutex::new(Delivery::default()));
    let app = App::new(AppSpec::new(
        "Call video proof",
        (1280.0, 400.0),
        State::default,
        view,
    ));
    let handle = app.handle();
    let runtime = tokio::runtime::Handle::current();
    let measured = Arc::clone(&delivery);
    let worker = std::thread::Builder::new()
        .name("call-proof-rtp".into())
        .spawn(move || {
            runtime
                .block_on(measure(&address, &password, &settings, handle, measured))
                .map_err(|error| error.to_string())
        })?;
    let window = app.try_run();
    let outcome = worker
        .join()
        .map_err(|_| "the proof's call worker panicked")?;
    window?;
    let report = outcome?;
    println!("{report}");
    Ok(())
}

fn env_u64(key: &str, default: u64) -> Result<u64> {
    match std::env::var(key) {
        Ok(value) if !value.is_empty() => Ok(value.parse()?),
        _ => Ok(default),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the window shows: the remote camera, the publisher's preview and the message video.
#[derive(Default)]
struct State {
    remote: Option<CallVideo>,
    preview: Option<CallVideo>,
    playback: Option<CallVideo>,
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    let theme = rune::tok::theme(cx.system_dark());
    let tile = |video: Option<&CallVideo>| {
        let tile = el()
            .w_full()
            .h_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .center();
        match video {
            Some(video) => tile.native_surface(video.surface(), SurfaceFit::Fill),
            None => tile.child(text("Waiting").color(theme.text)),
        }
    };
    col().w_full().h_full().fill(theme.bg).child(
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(tile(state.remote.as_ref()))
            .child(tile(state.preview.as_ref()))
            .child(tile(state.playback.as_ref())),
    )
}

/// The remote camera's frames on their way to the screen.
#[derive(Default)]
struct Delivery {
    measuring: bool,
    /// Pushed and not yet drawn, by presenter and frame id.
    pushed: HashMap<(u64, u64), PushedFrame>,
    /// Decoder output to drawn (GPU work finished), per frame drawn.
    latency_ms: Vec<f64>,
    drawn_at: Vec<Instant>,
    pushed_count: u64,
    /// Sizes pushed, in pixels.
    sizes: std::collections::BTreeSet<[u32; 2]>,
}

impl Delivery {
    fn pushed(&mut self, presenter: u64, frame: PushedFrame) {
        if !self.measuring {
            return;
        }
        self.pushed_count += 1;
        self.sizes.insert(frame.size_px);
        // Frames replaced on the surface before a draw are never drawn: keep the map bounded.
        let stale = frame.pushed_at.checked_sub(Duration::from_secs(2));
        self.pushed
            .retain(|_, pushed| stale.is_none_or(|stale| pushed.pushed_at > stale));
        self.pushed.insert((presenter, frame.frame_id), frame);
    }

    fn drawn(&mut self, presenter: u64, frame_id: u64, completed_at: Instant) {
        if !self.measuring {
            return;
        }
        // A frame redrawn (a resize) reports again: only its first draw counts.
        if let Some(frame) = self.pushed.remove(&(presenter, frame_id)) {
            let latency = completed_at.saturating_duration_since(frame.arrived_at);
            self.latency_ms.push(latency.as_secs_f64() * 1000.0);
            self.drawn_at.push(completed_at);
        }
    }
}

/// A presenter for `destination` whose frames `delivery` counts, redrawing `handle`'s window.
fn presenter(
    destination: Arc<CpuVideoDestination>,
    serial: u64,
    delivery: &Arc<Mutex<Delivery>>,
    handle: &AppHandle<State>,
) -> CallVideo {
    let video = CallVideo::new(destination);
    let wake = handle.clone();
    video.surface().set_waker(Arc::new(move || wake.wake()));
    let pushed = Arc::clone(delivery);
    video.observe(Arc::new(move |frame| lock(&pushed).pushed(serial, frame)));
    let drawn = Arc::clone(delivery);
    video.surface().set_observer(Arc::new(move |timing| {
        if let Some(completed_at) = timing.completed_at {
            lock(&drawn).drawn(serial, timing.frame_id, completed_at);
        }
    }));
    video
}

async fn measure(
    address: &str,
    password: &str,
    settings: &Settings,
    handle: AppHandle<State>,
    delivery: Arc<Mutex<Delivery>>,
) -> Result<String> {
    let setup = async {
        let (a, b, owner, channel) = backend_room(address, password).await?;
        let mut publisher = Endpoint::join(&a, &channel, 520.0, settings.camera).await?;
        let mut receiver = Endpoint::join(&b, &channel, 760.0, "green").await?;
        while !publisher.connected || !receiver.connected {
            drive(&mut publisher, &mut receiver).await?;
        }
        publisher.camera_on().await?;
        while publisher.answer_count < 2 {
            drive(&mut publisher, &mut receiver).await?;
        }
        Ok::<_, Box<dyn std::error::Error>>((publisher, receiver, owner))
    };
    let (mut publisher, mut receiver, owner) = tokio::time::timeout(SETUP_TIMEOUT, setup).await??;
    let result = present(
        &mut publisher,
        &mut receiver,
        owner,
        &handle,
        &delivery,
        settings,
    )
    .await;
    handle.update(|state, _| {
        state.remote = None;
        state.preview = None;
        state.playback = None;
    });
    handle.quit();
    let (publisher_left, receiver_left) = tokio::join!(
        tokio::time::timeout(DRAIN_TIMEOUT, publisher.leave()),
        tokio::time::timeout(DRAIN_TIMEOUT, receiver.leave()),
    );
    let report = result?;
    publisher_left??;
    receiver_left??;
    Ok(report)
}

async fn present(
    publisher: &mut Endpoint,
    receiver: &mut Endpoint,
    owner: Uuid,
    handle: &AppHandle<State>,
    delivery: &Arc<Mutex<Delivery>>,
    settings: &Settings,
) -> Result<String> {
    let preview = Arc::new(CpuVideoDestination::new(
        VideoDestinationId::from_raw(9_000),
        VideoTarget {
            participant: owner,
            kind: VideoKind::Camera,
        },
    ));
    publisher.preview(Some(&preview))?;
    let shown = presenter(Arc::clone(&preview), 0, &Arc::default(), handle);
    shown.set_mirrored(true);
    handle.update(move |state, _| state.preview = Some(shown));

    let limit = Instant::now() + SETUP_TIMEOUT;
    let mut retries = 0u32;
    let remote = loop {
        if let Some(remote) = receiver.video.get(&(owner, VideoKind::Camera))
            && receiver
                .publisher_tracks
                .contains_key(&(owner, VideoKind::Camera))
        {
            break Arc::clone(remote);
        }
        if Instant::now() > limit {
            return Err("the receiver never got the camera's route".into());
        }
        if retries.is_multiple_of(25) {
            receiver.interest(owner, VideoKind::Camera, true).await?;
        }
        retries += 1;
        drive(publisher, receiver).await?;
    };
    let mut serial = 1;
    let video = presenter(remote, serial, delivery, handle);
    handle.update(move |state, _| state.remote = Some(video));
    run_for(publisher, receiver, settings.warm_up).await?;

    let playback = match &settings.playback {
        Some(clip) => {
            let (playing, video) = message_load::start(clip)?;
            let wake = handle.clone();
            video.surface().set_waker(Arc::new(move || wake.wake()));
            handle.update(move |state, _| state.playback = Some(video));
            Some(playing)
        }
        None => None,
    };
    lock(delivery).measuring = true;
    let before = process_usage::sample();
    let threads_before = process_usage::threads_cpu_seconds();
    let decoded_before = telemetry::take_snapshot().decoded_frames;
    let started = Instant::now();
    let step = settings.span / u32::try_from(settings.replacements + 1)?;
    let mut plateau = Vec::new();
    for _ in 0..settings.replacements {
        run_for(publisher, receiver, step).await?;
        serial += 1;
        let fresh = receiver.replace_destination(owner, VideoKind::Camera)?;
        let video = presenter(fresh, serial, delivery, handle);
        // The old presenter is let go on the UI thread as the new one takes its place.
        handle.update(move |state, _| state.remote = Some(video));
        let usage = process_usage::sample();
        plateau.push((usage.threads, usage.fds, usage.rss_mib));
    }
    run_for(publisher, receiver, step).await?;
    let elapsed = started.elapsed();
    let after = process_usage::sample();
    let threads_after = process_usage::threads_cpu_seconds();
    let snapshot = telemetry::take_snapshot();
    lock(delivery).measuring = false;
    drop(playback);
    publisher.preview(None)?;
    let decoded = snapshot.decoded_frames.saturating_sub(decoded_before);
    Ok(report(
        &lock(delivery),
        &Window {
            started,
            elapsed,
            before,
            after,
            threads_s: threads_after
                .iter()
                .map(|(name, after)| {
                    let before = threads_before.get(name).copied().unwrap_or(0.0);
                    (name.clone(), after - before)
                })
                .collect(),
            decoded,
            decoder: snapshot.decoder_factory,
            plateau,
        },
    ))
}

/// Drives both endpoints for `span`.
async fn run_for(publisher: &mut Endpoint, receiver: &mut Endpoint, span: Duration) -> Result {
    let until = Instant::now() + span;
    while Instant::now() < until {
        drive(publisher, receiver).await?;
    }
    Ok(())
}

/// The measured span's process readings.
struct Window {
    started: Instant,
    elapsed: Duration,
    before: process_usage::Usage,
    after: process_usage::Usage,
    /// CPU seconds per thread name over the span.
    threads_s: Vec<(String, f64)>,
    decoded: u64,
    decoder: Option<String>,
    plateau: Vec<(usize, usize, u64)>,
}

fn report(delivery: &Delivery, window: &Window) -> String {
    let seconds = window.elapsed.as_secs_f64();
    let mut latency = delivery.latency_ms.clone();
    latency.sort_by(f64::total_cmp);
    let percentile = |p: f64| {
        let index = ((latency.len() as f64 - 1.0) * p).round();
        latency.get(index as usize).copied().unwrap_or(f64::NAN)
    };
    // The span's own edges count: a stall before the first or after the last frame is one.
    let mut edges = vec![window.started];
    edges.extend(delivery.drawn_at.iter().copied());
    edges.push(window.started + window.elapsed);
    let gaps = || {
        edges
            .windows(2)
            .map(|pair| pair[1].saturating_duration_since(pair[0]))
    };
    let freezes = gaps().filter(|gap| *gap > FREEZE).count();
    let longest_gap_ms = gaps().map(|gap| gap.as_millis()).max().unwrap_or(0);
    let mut threads = window.threads_s.clone();
    threads.sort_by(|a, b| b.1.total_cmp(&a.1));
    let busiest: Vec<String> = threads
        .iter()
        .take(10)
        .map(|(name, cpu_s)| format!("{name} {:.1}", cpu_s / seconds * 100.0))
        .collect();
    let engines: Vec<String> = window
        .after
        .engine_ns
        .iter()
        .map(|(engine, ns)| {
            let before = window.before.engine_ns.get(engine).copied().unwrap_or(0);
            let busy = ns.saturating_sub(before) as f64 / 1e9 / seconds * 100.0;
            format!("{engine} {busy:.2}%")
        })
        .collect();
    format!(
        "Rune presenter proof over {seconds:.1} s, decoder {}:\n\
         decoded {} ({:.1}/s), pushed {} ({:.1}/s), drawn {} ({:.1}/s)\n\
         decoder output to drawn: p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms\n\
         freezes > {} ms: {freezes}, longest gap {longest_gap_ms} ms\n\
         sizes drawn: {:?}\n\
         CPU: process {:.1}% of a core (both endpoints); busiest threads by name (% of a core): {}\n\
         GPU engines (this process): {}\n\
         RSS {} -> {} MiB, VRAM {} -> {} MiB, threads {} -> {}, FDs {} -> {}\n\
         after each replacement (threads, FDs, RSS MiB): {:?}",
        window.decoder.as_deref().unwrap_or("unknown"),
        window.decoded,
        window.decoded as f64 / seconds,
        delivery.pushed_count,
        delivery.pushed_count as f64 / seconds,
        delivery.drawn_at.len(),
        delivery.drawn_at.len() as f64 / seconds,
        percentile(0.5),
        percentile(0.95),
        percentile(1.0),
        FREEZE.as_millis(),
        delivery.sizes,
        (window.after.cpu_s - window.before.cpu_s) / seconds * 100.0,
        busiest.join(", "),
        engines.join(", "),
        window.before.rss_mib,
        window.after.rss_mib,
        window.before.vram_mib,
        window.after.vram_mib,
        window.before.threads,
        window.after.threads,
        window.before.fds,
        window.after.fds,
        window.plateau,
    )
}
