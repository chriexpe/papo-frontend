//! Engine-level regressions for non-blocking capture startup (`NULL -> READY -> PAUSED -> PLAYING`):
//! a fake source that reaches `READY` and deliberately blocks inside `READY -> PAUSED` must never
//! stall the call engine loop for Stop sharing, Turn camera off, replacement, or Leave, and after
//! releasing the latch the canceled source must never publish, must return to `Null`, and must
//! release its host screen handle exactly once.

use crate::{
    CpuVideoDestination, GstreamerMediaFactory, HostScreen, MediaDevices, ReceiveSlots,
    SyntheticCamera, synthetic_camera,
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_sdp as sdp;
use gstreamer_webrtc as rtc;
use papo_sdk::{
    CallAttemptId, CameraFacing, CameraFailure, CaptureState, InitialMediaSettings, MediaCommand,
    MediaEngineFactory, MediaLease, MediaReport, MediaReportKind, MediaReportSink, ScreenShareEnd,
    ScreenSource, Uuid, VideoCodec, VideoDestination, VideoDestinationId, VideoKind, VideoTarget,
};
use std::{
    collections::VecDeque,
    fs::OpenOptions,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

const PATIENCE: Duration = Duration::from_secs(10);
/// One 64x64 I420 frame (6,144 bytes — fits inside a single Linux pipe buffer so releasing the
/// FIFO latch never blocks even if the reader tears down immediately).
const I420_64X64_FRAME_BYTES: usize = 64 * 64 * 3 / 2;

static FIFO_SEQ: AtomicU64 = AtomicU64::new(0);

/// A GStreamer source bin (`filesrc location=<fifo> ! rawvideoparse ...`) that transitions
/// `NULL -> READY` immediately and blocks synchronously inside `READY -> PAUSED` on `open(fifo)`
/// until [`BlockingSource::release_latch`] opens the FIFO for writing.
struct BlockingSource {
    fifo_path: PathBuf,
    filesrc: gst::Element,
    released_latch: bool,
}

impl BlockingSource {
    fn new() -> (Self, gst::Element) {
        crate::init_gstreamer().expect("GStreamer available");
        let id = FIFO_SEQ.fetch_add(1, Ordering::Relaxed);
        let fifo_path = std::env::temp_dir().join(format!(
            "papo-ready-to-paused-latch-{}-{id}.fifo",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&fifo_path);
        let status = Command::new("mkfifo")
            .arg(&fifo_path)
            .status()
            .expect("mkfifo available");
        assert!(
            status.success(),
            "mkfifo failed for {}",
            fifo_path.display()
        );

        let bin = gst::parse::bin_from_description(
            &format!(
                "filesrc name=blocker location={} ! queue ! \
                 rawvideoparse format=i420 width=64 height=64 framerate=30/1",
                fifo_path.display()
            ),
            true,
        )
        .expect("blocking filesrc bin");
        let filesrc = bin.by_name("blocker").expect("blocker filesrc");
        let handle = Self {
            fifo_path,
            filesrc,
            released_latch: false,
        };
        (handle, bin.upcast())
    }

    /// Waits until `filesrc` has reached `READY` and settled into blocking inside `READY -> PAUSED`.
    async fn wait_blocked_in_ready_to_paused(&self) {
        let deadline = Instant::now() + PATIENCE;
        while self.filesrc.current_state() != gst::State::Ready {
            assert!(
                Instant::now() < deadline,
                "source never reached READY (current={:?})",
                self.filesrc.current_state()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // Let the worker enter `filesrc`'s `READY -> PAUSED` `open(fifo)` call and confirm it
        // stays held in `READY` rather than advancing to `PAUSED` or `PLAYING`.
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(
            self.filesrc.current_state(),
            gst::State::Ready,
            "source did not stay blocked in READY -> PAUSED"
        );
    }

    /// Unblocks `open(fifo)` and writes one valid I420 frame so a non-canceled open would succeed
    /// and produce video frames. Asserts via `O_WRONLY | O_NONBLOCK` that `filesrc` was actually
    /// blocked inside `open(fifo, O_RDONLY)` (`READY -> PAUSED`) when called.
    fn release_latch(&mut self) {
        self.release_latch_inner(true, true);
    }

    /// Unblocks `open(fifo)` without writing any frame bytes (so `flowed()` remains `false`).
    fn release_latch_empty(&mut self) {
        self.release_latch_inner(true, false);
    }

    fn release_latch_inner(&mut self, require_reader: bool, write_frame: bool) {
        if self.released_latch {
            return;
        }
        self.released_latch = true;
        // `O_NONBLOCK` on Linux (`0o4000`): succeeds only if `filesrc` is actively blocked in
        // `open(O_RDONLY)`, and returns `ENXIO` otherwise without hanging.
        const O_NONBLOCK: i32 = 0o4000;
        let opened = OpenOptions::new()
            .write(true)
            .custom_flags(O_NONBLOCK)
            .open(&self.fifo_path);
        match opened {
            Ok(mut writer) => {
                if write_frame {
                    let frame = vec![0u8; I420_64X64_FRAME_BYTES];
                    let _ = writer.write_all(&frame);
                    let _ = writer.flush();
                }
            }
            Err(error) if require_reader => {
                panic!(
                    "expected filesrc to be blocked in READY -> PAUSED open(fifo) at latch \
                     release, but O_WRONLY|O_NONBLOCK failed: {error}"
                );
            }
            Err(_) => {}
        }
    }

    /// Waits until `filesrc` has returned all the way to `gst::State::Null`.
    async fn wait_null(&self) {
        let deadline = Instant::now() + PATIENCE;
        while self.filesrc.current_state() != gst::State::Null {
            assert!(
                Instant::now() < deadline,
                "canceled source did not return to Null (state={:?})",
                self.filesrc.current_state()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

impl Drop for BlockingSource {
    fn drop(&mut self) {
        self.release_latch_inner(false, false);
        let _ = std::fs::remove_file(&self.fifo_path);
    }
}

struct TestDevices {
    cameras: Mutex<VecDeque<gst::Element>>,
}

impl TestDevices {
    fn new(cameras: Vec<gst::Element>) -> Self {
        Self {
            cameras: Mutex::new(cameras.into()),
        }
    }
}

impl MediaDevices for TestDevices {
    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink")
            .property("sync", false)
            .property("async", false)
            .build()
            .ok()
    }

    fn microphone(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .build()
            .ok()
    }

    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        self.cameras
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .or_else(synthetic_camera)
    }
}

struct NegotiatedEngine {
    lease: Box<dyn MediaLease>,
    reports: mpsc::Receiver<MediaReport>,
}

impl NegotiatedEngine {
    async fn start(devices: Arc<dyn MediaDevices>) -> Self {
        let factory = GstreamerMediaFactory::new(
            devices,
            ReceiveSlots {
                video: 1,
                audio: 1,
                screen_audio: 0,
            },
        );
        let (sink, reports) = MediaReportSink::channel(4096);
        let lease = factory
            .start(
                CallAttemptId::from_raw(1),
                vec![],
                InitialMediaSettings {
                    muted: true,
                    ..InitialMediaSettings::default()
                },
                sink,
            )
            .await
            .expect("engine started");
        let mut engine = Self { lease, reports };
        engine.send(MediaCommand::StartNegotiation {
            video_codec: VideoCodec::Vp8,
        });
        let offer = match engine
            .next(|kind| matches!(kind, MediaReportKind::LocalOffer { .. }))
            .await
        {
            MediaReportKind::LocalOffer { sdp, .. } => sdp,
            _ => unreachable!(),
        };
        let answer = answer_sdp(&offer).await;
        engine.send(MediaCommand::RemoteAnswer { sdp: answer });
        engine
    }

    fn send(&self, command: MediaCommand) {
        self.lease.send(command).expect("engine command accepted");
    }

    async fn next(&mut self, wanted: impl Fn(&MediaReportKind) -> bool) -> MediaReportKind {
        tokio::time::timeout(PATIENCE, async {
            loop {
                let report = self.reports.recv().await.expect("reports open");
                if let MediaReportKind::Fatal(error) = report.kind {
                    panic!("engine fatal error: {error:?}");
                }
                if wanted(&report.kind) {
                    return report.kind;
                }
            }
        })
        .await
        .expect("expected engine report in time")
    }

    async fn reports_within(&mut self, span: Duration) -> Vec<MediaReportKind> {
        let mut seen = Vec::new();
        let _ = tokio::time::timeout(span, async {
            while let Some(report) = self.reports.recv().await {
                seen.push(report.kind);
            }
        })
        .await;
        seen
    }

    async fn drain(mut self) {
        self.lease.stop();
        self.next(|kind| matches!(kind, MediaReportKind::Drained))
            .await;
    }
}

/// Generates a local SDP answer for `offer_sdp` so the engine reaches a negotiated state where any
/// non-canceled capture open would immediately offer a publication.
async fn answer_sdp(offer_sdp: &str) -> String {
    let pipeline = gst::Pipeline::new();
    let webrtc = gst::ElementFactory::make("webrtcbin").build().unwrap();
    pipeline.add(&webrtc).unwrap();
    pipeline.set_state(gst::State::Playing).unwrap();
    let offer = rtc::WebRTCSessionDescription::new(
        rtc::WebRTCSDPType::Offer,
        sdp::SDPMessage::parse_buffer(offer_sdp.as_bytes()).unwrap(),
    );
    run_promise(|promise| {
        webrtc.emit_by_name::<()>("set-remote-description", &[&offer, promise]);
    })
    .await;
    let reply = run_promise(|promise| {
        webrtc.emit_by_name::<()>("create-answer", &[&None::<gst::Structure>, promise]);
    })
    .await
    .expect("create-answer reply");
    let answer = reply
        .get::<rtc::WebRTCSessionDescription>("answer")
        .unwrap();
    let text = answer.sdp().as_text().unwrap();
    let _ = pipeline.set_state(gst::State::Null);
    text
}

async fn run_promise(fire: impl FnOnce(&gst::Promise)) -> Option<gst::Structure> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let tx = Mutex::new(Some(tx));
    let promise = gst::Promise::with_change_func(move |reply| {
        let structure = reply.ok().flatten().map(ToOwned::to_owned);
        if let Some(tx) = tx.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = tx.send(structure);
        }
    });
    fire(&promise);
    tokio::time::timeout(PATIENCE, rx)
        .await
        .expect("GStreamer promise timed out")
        .expect("GStreamer promise dropped")
}

/// Builds a blocking `HostScreen` whose release callback asserts `filesrc` is already in `Null`
/// and counts how many times release runs.
fn blocking_host_screen() -> (BlockingSource, Arc<dyn ScreenSource>, Arc<AtomicUsize>) {
    let (blocker, element) = BlockingSource::new();
    let filesrc = blocker.filesrc.clone();
    let releases = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&releases);
    let screen: Arc<dyn ScreenSource> = Arc::new(HostScreen::from_element(element, move || {
        assert_eq!(
            filesrc.current_state(),
            gst::State::Null,
            "host screen released before capture source returned to Null"
        );
        count.fetch_add(1, Ordering::AcqRel);
    }));
    (blocker, screen, releases)
}

#[tokio::test]
async fn screen_share_stop_sharing_handled_while_ready_to_paused_blocks() {
    let mut engine = NegotiatedEngine::start(Arc::new(TestDevices::new(vec![]))).await;
    let (mut blocker, screen, releases) = blocking_host_screen();

    engine.send(MediaCommand::SetScreenShare {
        source: Some(screen),
        request: 1,
    });
    blocker.wait_blocked_in_ready_to_paused().await;
    assert_eq!(releases.load(Ordering::Acquire), 0);

    // Stop sharing while READY -> PAUSED is still blocked. Queue a report-emitting command right
    // behind Stop sharing on the engine's FIFO command channel to prove the engine itself
    // processed Stop sharing while startup remained held.
    engine.send(MediaCommand::SetScreenShare {
        source: None,
        request: 2,
    });
    engine.send(MediaCommand::SetMuted { muted: false });
    let report = engine
        .next(|kind| matches!(kind, MediaReportKind::MicCapture(CaptureState::Active)))
        .await;
    assert!(matches!(
        report,
        MediaReportKind::MicCapture(CaptureState::Active)
    ));
    assert_eq!(
        blocker.filesrc.current_state(),
        gst::State::Ready,
        "engine handled Stop sharing while source remained blocked in READY -> PAUSED"
    );
    assert_eq!(releases.load(Ordering::Acquire), 0);

    // Release the latch: canceled capture must drop to Null, release HostScreen exactly once, and
    // never publish a screen offer.
    blocker.release_latch();
    blocker.wait_null().await;
    let deadline = Instant::now() + PATIENCE;
    while releases.load(Ordering::Acquire) == 0 {
        assert!(Instant::now() < deadline, "HostScreen was never released");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let later = engine.reports_within(Duration::from_millis(300)).await;
    assert!(
        !later.iter().any(|kind| matches!(
            kind,
            MediaReportKind::LocalOffer { publishing, .. } if publishing.screen
        )),
        "canceled screen share published after latch release: {later:?}"
    );
    assert!(
        !later.iter().any(|kind| matches!(
            kind,
            MediaReportKind::ScreenShareEnded { .. } | MediaReportKind::Fatal(_)
        )),
        "unexpected reports after canceled screen share: {later:?}"
    );
    assert_eq!(releases.load(Ordering::Acquire), 1);

    engine.drain().await;
    assert_eq!(releases.load(Ordering::Acquire), 1);
}

#[tokio::test]
async fn screen_share_leave_handled_while_ready_to_paused_blocks() {
    let mut engine = NegotiatedEngine::start(Arc::new(TestDevices::new(vec![]))).await;
    let (mut blocker, screen, releases) = blocking_host_screen();

    engine.send(MediaCommand::SetScreenShare {
        source: Some(screen),
        request: 1,
    });
    blocker.wait_blocked_in_ready_to_paused().await;
    assert_eq!(releases.load(Ordering::Acquire), 0);

    // Leave while READY -> PAUSED is still blocked: engine must drain completely before the latch
    // is released.
    engine.lease.stop();
    let mut saw_screen_offer = false;
    tokio::time::timeout(PATIENCE, async {
        loop {
            let report = engine.reports.recv().await.expect("reports open");
            match report.kind {
                MediaReportKind::Drained => break,
                MediaReportKind::LocalOffer { publishing, .. } if publishing.screen => {
                    saw_screen_offer = true;
                }
                MediaReportKind::Fatal(error) => panic!("unexpected fatal on Leave: {error:?}"),
                _ => {}
            }
        }
    })
    .await
    .expect("engine drained while capture remained blocked in READY -> PAUSED");
    assert!(!saw_screen_offer);
    assert_eq!(blocker.filesrc.current_state(), gst::State::Ready);
    assert_eq!(releases.load(Ordering::Acquire), 0);

    // Release the latch after Leave completed: source returns to Null and releases once.
    blocker.release_latch();
    blocker.wait_null().await;
    let deadline = Instant::now() + PATIENCE;
    while releases.load(Ordering::Acquire) == 0 {
        assert!(Instant::now() < deadline, "HostScreen was never released");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(releases.load(Ordering::Acquire), 1);
}

#[tokio::test]
async fn screen_share_replacement_while_ready_to_paused_blocks_fences_stale_open() {
    let mut engine = NegotiatedEngine::start(Arc::new(TestDevices::new(vec![]))).await;
    let (mut blocker, blocked_screen, blocked_releases) = blocking_host_screen();

    engine.send(MediaCommand::SetScreenShare {
        source: Some(blocked_screen),
        request: 1,
    });
    blocker.wait_blocked_in_ready_to_paused().await;

    // Replace with a working synthetic screen while the first source is still held in
    // READY -> PAUSED: the replacement must open and publish immediately.
    let replacement_releases = Arc::new(AtomicUsize::new(0));
    let replacement_count = Arc::clone(&replacement_releases);
    let replacement: Arc<dyn ScreenSource> = Arc::new(HostScreen::synthetic(
        SyntheticCamera::default(),
        move || {
            replacement_count.fetch_add(1, Ordering::AcqRel);
        },
    ));
    engine.send(MediaCommand::SetScreenShare {
        source: Some(replacement),
        request: 2,
    });
    let published = engine
        .next(|kind| {
            matches!(
                kind,
                MediaReportKind::LocalOffer { publishing, .. } if publishing.screen
            )
        })
        .await;
    assert!(matches!(
        published,
        MediaReportKind::LocalOffer { publishing, .. } if publishing.screen
    ));
    assert_eq!(blocker.filesrc.current_state(), gst::State::Ready);
    assert_eq!(blocked_releases.load(Ordering::Acquire), 0);

    // Releasing the stale first source's latch must drop it cleanly without disrupting the active
    // replacement share.
    blocker.release_latch();
    blocker.wait_null().await;
    let deadline = Instant::now() + PATIENCE;
    while blocked_releases.load(Ordering::Acquire) == 0 {
        assert!(
            Instant::now() < deadline,
            "replaced HostScreen was never released"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let later = engine.reports_within(Duration::from_millis(250)).await;
    assert!(
        !later.iter().any(|kind| matches!(
            kind,
            MediaReportKind::ScreenShareEnded { .. } | MediaReportKind::Fatal(_)
        )),
        "stale screen open disrupted replacement share: {later:?}"
    );
    assert_eq!(blocked_releases.load(Ordering::Acquire), 1);
    assert_eq!(replacement_releases.load(Ordering::Acquire), 0);

    engine.drain().await;
    assert_eq!(blocked_releases.load(Ordering::Acquire), 1);
    assert_eq!(replacement_releases.load(Ordering::Acquire), 1);
}

#[tokio::test]
async fn camera_turn_off_handled_while_ready_to_paused_blocks_and_fences_stale_open() {
    let (mut blocker, blocked_camera) = BlockingSource::new();
    let devices = Arc::new(TestDevices::new(vec![blocked_camera]));
    let mut engine = NegotiatedEngine::start(devices).await;

    engine.send(MediaCommand::SetCamera {
        on: true,
        request: 1,
    });
    blocker.wait_blocked_in_ready_to_paused().await;

    // Turn camera off while READY -> PAUSED is held, and confirm the engine processed it via a
    // report-emitting command queued behind SetCamera(false).
    engine.send(MediaCommand::SetCamera {
        on: false,
        request: 2,
    });
    engine.send(MediaCommand::SetMuted { muted: false });
    let report = engine
        .next(|kind| matches!(kind, MediaReportKind::MicCapture(CaptureState::Active)))
        .await;
    assert!(matches!(
        report,
        MediaReportKind::MicCapture(CaptureState::Active)
    ));
    assert_eq!(blocker.filesrc.current_state(), gst::State::Ready);

    // Release the latch: canceled camera must return to Null and never become active or publish.
    blocker.release_latch();
    blocker.wait_null().await;
    let later = engine.reports_within(Duration::from_millis(300)).await;
    assert!(
        !later.iter().any(|kind| matches!(
            kind,
            MediaReportKind::CameraCapture(CaptureState::Active)
                | MediaReportKind::CameraFailed { .. }
                | MediaReportKind::Fatal(_)
        )),
        "canceled camera emitted unexpected reports: {later:?}"
    );
    assert!(
        !later.iter().any(|kind| matches!(
            kind,
            MediaReportKind::LocalOffer { publishing, .. } if publishing.camera
        )),
        "canceled camera published after latch release: {later:?}"
    );

    // Re-enabling camera opens the next healthy device cleanly and publishes.
    engine.send(MediaCommand::SetCamera {
        on: true,
        request: 3,
    });
    let active = engine
        .next(|kind| matches!(kind, MediaReportKind::CameraCapture(CaptureState::Active)))
        .await;
    assert!(matches!(
        active,
        MediaReportKind::CameraCapture(CaptureState::Active)
    ));
    let offer = engine
        .next(|kind| {
            matches!(
                kind,
                MediaReportKind::LocalOffer { publishing, .. } if publishing.camera
            )
        })
        .await;
    assert!(matches!(
        offer,
        MediaReportKind::LocalOffer { publishing, .. } if publishing.camera
    ));
    assert_eq!(blocker.filesrc.current_state(), gst::State::Null);

    engine.drain().await;
}

#[tokio::test]
async fn camera_leave_handled_while_ready_to_paused_blocks() {
    let (mut blocker, blocked_camera) = BlockingSource::new();
    let devices = Arc::new(TestDevices::new(vec![blocked_camera]));
    let mut engine = NegotiatedEngine::start(devices).await;

    engine.send(MediaCommand::SetCamera {
        on: true,
        request: 1,
    });
    blocker.wait_blocked_in_ready_to_paused().await;

    // Leave while camera READY -> PAUSED is held: engine must emit Drained before latch release.
    engine.lease.stop();
    let mut saw_camera_activity = false;
    tokio::time::timeout(PATIENCE, async {
        loop {
            let report = engine.reports.recv().await.expect("reports open");
            match report.kind {
                MediaReportKind::Drained => break,
                MediaReportKind::CameraCapture(CaptureState::Active) => {
                    saw_camera_activity = true;
                }
                MediaReportKind::LocalOffer { publishing, .. } if publishing.camera => {
                    saw_camera_activity = true;
                }
                MediaReportKind::Fatal(error) => panic!("unexpected fatal on Leave: {error:?}"),
                _ => {}
            }
        }
    })
    .await
    .expect("engine drained while camera remained blocked in READY -> PAUSED");
    assert!(!saw_camera_activity);
    assert_eq!(blocker.filesrc.current_state(), gst::State::Ready);

    blocker.release_latch();
    blocker.wait_null().await;
}

#[tokio::test]
async fn preview_only_camera_startup_error_before_opened_completion_is_preserved() {
    let (mut blocker, blocked_camera) = BlockingSource::new();
    let devices = Arc::new(TestDevices::new(vec![blocked_camera]));
    let mut engine = NegotiatedEngine::start(devices).await;

    let preview: Arc<dyn VideoDestination> = Arc::new(CpuVideoDestination::new(
        VideoDestinationId::from_raw(1),
        VideoTarget {
            participant: Uuid::nil(),
            kind: VideoKind::Camera,
        },
    ));
    engine.send(MediaCommand::SetLocalPreview {
        destination: Some(preview),
    });
    blocker.wait_blocked_in_ready_to_paused().await;

    // Post a Busy bus error while `CameraCapture::open` is still inside `READY -> PAUSED`
    // (before `Event::CameraOpened` even exists). Monitoring installed before `Playing` must
    // forward it by serial and retain it on `PendingOpen`.
    let error = gst::message::Error::builder(gst::ResourceError::Busy, "preview busy")
        .src(&blocker.filesrc)
        .build();
    assert!(blocker.filesrc.post_message(error).is_ok());

    // Ensure the engine loop has already processed the pre-completion failure event before we
    // unblock `open` and emit `Event::CameraOpened`.
    engine.send(MediaCommand::SetMuted { muted: false });
    engine
        .next(|kind| matches!(kind, MediaReportKind::MicCapture(CaptureState::Active)))
        .await;

    blocker.release_latch();
    let mut saw_unavailable = false;
    let mut saw_busy_failed = false;
    let mut saw_active = false;
    tokio::time::timeout(PATIENCE, async {
        while !(saw_unavailable && saw_busy_failed) {
            let report = engine.reports.recv().await.expect("reports open");
            match report.kind {
                MediaReportKind::CameraCapture(CaptureState::Unavailable) => {
                    saw_unavailable = true;
                }
                MediaReportKind::CameraCapture(CaptureState::Active) => {
                    saw_active = true;
                }
                MediaReportKind::CameraFailed {
                    failure: CameraFailure::Busy,
                    ..
                } => {
                    saw_busy_failed = true;
                }
                MediaReportKind::Fatal(err) => panic!("unexpected fatal: {err:?}"),
                _ => {}
            }
        }
    })
    .await
    .expect("preview-only camera reported Unavailable + CameraFailed(Busy)");
    assert!(
        !saw_active,
        "failed preview-only camera must not report Active"
    );
    blocker.wait_null().await;

    engine.drain().await;
}

#[tokio::test]
async fn screen_eos_before_opened_completion_is_preserved_end_to_end() {
    let mut engine = NegotiatedEngine::start(Arc::new(TestDevices::new(vec![]))).await;
    let (mut blocker, element) = BlockingSource::new();
    let src_pad = element.static_pad("src").expect("bin src pad");
    let filesrc = blocker.filesrc.clone();
    let releases = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&releases);
    let screen: Arc<dyn ScreenSource> = Arc::new(HostScreen::from_element(element, move || {
        assert_eq!(filesrc.current_state(), gst::State::Null);
        count.fetch_add(1, Ordering::AcqRel);
    }));

    engine.send(MediaCommand::SetScreenShare {
        source: Some(screen),
        request: 1,
    });
    blocker.wait_blocked_in_ready_to_paused().await;

    // Push EOS downstream into the already-PAUSED capture chain while `filesrc` is still blocked
    // inside `READY -> PAUSED`, delivering `Event::ScreenEnded(1)` before `Event::ScreenOpened(1)`.
    let peer_pad = src_pad.peer().expect("capture chain linked");
    assert!(peer_pad.send_event(gst::event::Eos::new()));
    engine.send(MediaCommand::SetMuted { muted: false });
    engine
        .next(|kind| matches!(kind, MediaReportKind::MicCapture(CaptureState::Active)))
        .await;
    assert_eq!(releases.load(Ordering::Acquire), 0);

    blocker.release_latch();
    let ended = engine
        .next(|kind| matches!(kind, MediaReportKind::ScreenShareEnded { .. }))
        .await;
    assert!(matches!(
        ended,
        MediaReportKind::ScreenShareEnded {
            end: ScreenShareEnd::Ended,
            request: 1
        }
    ));
    blocker.wait_null().await;
    let deadline = Instant::now() + PATIENCE;
    while releases.load(Ordering::Acquire) == 0 {
        assert!(Instant::now() < deadline, "HostScreen was never released");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(releases.load(Ordering::Acquire), 1);

    engine.drain().await;
}

#[tokio::test]
async fn screen_startup_error_before_opened_completion_is_preserved_end_to_end() {
    let mut engine = NegotiatedEngine::start(Arc::new(TestDevices::new(vec![]))).await;
    let (mut blocker, screen, releases) = blocking_host_screen();

    engine.send(MediaCommand::SetScreenShare {
        source: Some(screen),
        request: 1,
    });
    blocker.wait_blocked_in_ready_to_paused().await;

    // Post a bus error while `ScreenCapture::open` is still inside `READY -> PAUSED`, delivering
    // `Event::ScreenCaptureFailed { serial: 1, flowed: false }` before `Event::ScreenOpened(1)`.
    let error = gst::message::Error::builder(gst::StreamError::Failed, "screen startup error")
        .src(&blocker.filesrc)
        .build();
    assert!(blocker.filesrc.post_message(error).is_ok());
    engine.send(MediaCommand::SetMuted { muted: false });
    engine
        .next(|kind| matches!(kind, MediaReportKind::MicCapture(CaptureState::Active)))
        .await;
    assert_eq!(releases.load(Ordering::Acquire), 0);

    blocker.release_latch_empty();
    let ended = engine
        .next(|kind| matches!(kind, MediaReportKind::ScreenShareEnded { .. }))
        .await;
    assert!(matches!(
        ended,
        MediaReportKind::ScreenShareEnded {
            end: ScreenShareEnd::Failed,
            request: 1
        }
    ));
    blocker.wait_null().await;
    let deadline = Instant::now() + PATIENCE;
    while releases.load(Ordering::Acquire) == 0 {
        assert!(Instant::now() < deadline, "HostScreen was never released");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(releases.load(Ordering::Acquire), 1);

    engine.drain().await;
}
