//! The shared screen's own decisions on a real graph with an unnegotiated peer: what is captured
//! and offered, which offer introduces its line, how a share ends, and when the engine lets go of
//! its source. Negotiated publication is the SFU proof's.

use super::*;
use crate::{
    SyntheticCamera, camera::Camera, pipeline::element, platform::MediaDevices,
    synthetic_camera::synthetic_camera,
};
use gst::prelude::*;
use papo_sdk::{CameraFacing, InitialMediaSettings};
use std::{
    any::Any,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

struct Synthetic;

impl MediaDevices for Synthetic {
    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        synthetic_camera()
    }
}

/// A screen only another engine could capture.
struct Elsewhere;

impl ScreenSource for Elsewhere {
    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }
}

struct Graph {
    graph: gst::Pipeline,
    peer: gst::Element,
}

impl Graph {
    fn new() -> Self {
        crate::init_gstreamer().unwrap();
        let graph = gst::Pipeline::new();
        let peer = element("webrtcbin").unwrap();
        graph.add(&peer).unwrap();
        graph.set_state(gst::State::Playing).unwrap();
        Self { graph, peer }
    }

    fn host(&self, negotiated: bool) -> Host<'_> {
        Host {
            graph: &self.graph,
            peer: &self.peer,
            devices: &Synthetic,
            negotiated,
            introduction: std::cell::Cell::new(true),
            avoid_ssrcs: &[],
        }
    }
}

impl Drop for Graph {
    fn drop(&mut self) {
        let _ = self.graph.set_state(gst::State::Null);
    }
}

/// A synthetic screen, and whether it was released.
fn host_screen() -> (Arc<dyn ScreenSource>, Arc<AtomicBool>) {
    let released = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&released);
    let source = HostScreen::synthetic(SyntheticCamera::default(), move || {
        flag.store(true, Ordering::Release);
    });
    (Arc::new(source), released)
}

fn sharing() -> (Screen, mpsc::Receiver<Event>) {
    let (tx, flowing) = mpsc::channel(8);
    let events = EventQueue::new(tx, CancellationToken::new());
    let mut screen = Screen::new(events, Default::default());
    screen.set_codec(Codec::Vp8);
    (screen, flowing)
}

/// Reconciles `screen` and completes any off-loop source open it started.
async fn reconcile_open(
    screen: &mut Screen,
    events: &mut mpsc::Receiver<Event>,
    host: &Host<'_>,
) -> Steps {
    let mut steps = screen.reconcile(host).await;
    while screen.opening.is_some() {
        let event = tokio::time::timeout(Duration::from_secs(3), events.recv())
            .await
            .expect("the screen open within 3 s")
            .expect("the events go on");
        match event {
            Event::ScreenOpened(opened) => {
                let opened_steps = screen.finish_open(opened, host);
                steps.reports.extend(opened_steps.reports);
                steps.offer |= opened_steps.offer;
                let after = screen.reconcile(host).await;
                steps.reports.extend(after.reports);
                steps.offer |= after.offer;
            }
            _ => panic!("expected Event::ScreenOpened while opening"),
        }
    }
    steps
}

/// The next event, within 3 s: the first frame of a feed just attached.
async fn first_frame(events: &mut mpsc::Receiver<Event>) -> Event {
    tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("the first frame within 3 s")
        .expect("the events go on")
}

/// Shares `source` as `request` until its offer is asked for.
async fn publish(
    screen: &mut Screen,
    events: &mut mpsc::Receiver<Event>,
    graph: &Graph,
    source: &Arc<dyn ScreenSource>,
    request: u64,
) {
    screen.set_share(Some(Arc::clone(source)), request);
    assert!(
        !reconcile_open(screen, events, &graph.host(true))
            .await
            .offer
    );
    let Event::ScreenFlowing(watch) = first_frame(events).await else {
        panic!("expected the screen's first frame");
    };
    assert!(screen.frames_flowing(watch));
    assert!(screen.reconcile(&graph.host(true)).await.offer);
    assert!(screen.published());
}

fn ended(steps: &Steps) -> Option<(ScreenShareEnd, u64)> {
    steps.reports.iter().find_map(|report| match report {
        MediaReportKind::ScreenShareEnded { end, request } => Some((*end, *request)),
        _ => None,
    })
}

#[tokio::test]
async fn a_share_offers_after_its_first_frame_and_stopping_lets_go_of_its_source() {
    let graph = Graph::new();
    let (mut screen, mut events) = sharing();
    let (source, released) = host_screen();
    publish(&mut screen, &mut events, &graph, &source, 1).await;
    drop(source);
    assert!(!released.load(Ordering::Acquire), "the engine holds it");

    screen.set_share(None, 2);
    let steps = screen.reconcile(&graph.host(true)).await;
    assert!(steps.offer);
    assert!(!screen.published());
    assert!(released.load(Ordering::Acquire));
}

#[tokio::test]
async fn one_offer_introduces_one_new_line() {
    let graph = Graph::new();
    let (camera_tx, mut camera_rx) = mpsc::channel(8);
    let mut camera = Camera::new(
        &InitialMediaSettings::default(),
        EventQueue::new(camera_tx, CancellationToken::new()),
        Default::default(),
    );
    camera.set_codec(Codec::Vp8);
    let (mut screen, mut screen_rx) = sharing();
    let (source, _released) = host_screen();

    camera.set_publish(true, 1);
    screen.set_share(Some(Arc::clone(&source)), 1);
    let host = graph.host(true);
    camera.reconcile(&host).await;
    if let Some(Event::CameraOpened(opened)) =
        tokio::time::timeout(Duration::from_secs(3), camera_rx.recv())
            .await
            .unwrap()
    {
        camera.finish_open(opened, &host);
        camera.reconcile(&host).await;
    }
    reconcile_open(&mut screen, &mut screen_rx, &host).await;
    // Two first frames at one unnegotiated peer: the first parks there and can hold the other
    // line's encoder, so each first attach (watch 1) is said to flow here.
    assert!(camera.frames_flowing(1));
    assert!(screen.frames_flowing(1));

    // Both lines are ready: the camera's goes in this offer, the screen's in the next.
    let host = graph.host(true);
    assert!(camera.reconcile(&host).await.offer);
    assert!(!screen.reconcile(&host).await.offer);
    assert!(camera.published() && !screen.published());
    let next = graph.host(true);
    assert!(!camera.reconcile(&next).await.offer);
    assert!(screen.reconcile(&next).await.offer);
    assert!(screen.published());
}

#[tokio::test]
async fn another_screen_replaces_the_share_on_its_line_without_an_offer() {
    let graph = Graph::new();
    let (mut screen, mut events) = sharing();
    let (first, first_released) = host_screen();
    publish(&mut screen, &mut events, &graph, &first, 1).await;
    drop(first);

    let (second, second_released) = host_screen();
    screen.set_share(Some(Arc::clone(&second)), 2);
    let steps = reconcile_open(&mut screen, &mut events, &graph.host(true)).await;
    assert!(!steps.offer, "the server keeps the publication");
    assert!(screen.published());
    assert!(first_released.load(Ordering::Acquire));
    assert!(!second_released.load(Ordering::Acquire));
    // The new picture's first frame needs a negotiated line (the first one parks at an
    // unnegotiated peer and holds the encoder): the SFU proof's.
}

#[tokio::test]
async fn a_source_that_ends_ends_its_share_and_a_stale_end_is_ignored() {
    let graph = Graph::new();
    let (mut screen, mut events) = sharing();
    let (source, released) = host_screen();
    publish(&mut screen, &mut events, &graph, &source, 1).await;
    drop(source);

    assert!(screen.source_ended(7, true).is_none(), "another capture's");
    let steps = screen.source_ended(1, true).expect("the current capture's");
    assert_eq!(ended(&steps), Some((ScreenShareEnd::Ended, 1)));
    assert!(steps.offer);
    assert!(!screen.sharing());
    assert!(released.load(Ordering::Acquire));
}

#[tokio::test]
async fn a_screen_this_engine_cannot_capture_fails_the_share_at_once() {
    let graph = Graph::new();
    let (mut screen, _events) = sharing();
    screen.set_share(Some(Arc::new(Elsewhere)), 3);
    let steps = screen.reconcile(&graph.host(false)).await;
    assert_eq!(ended(&steps), Some((ScreenShareEnd::Failed, 3)));
    assert!(!steps.offer);
    assert!(!screen.sharing());
}

#[tokio::test]
async fn a_share_asked_for_before_the_codec_waits_for_it() {
    let graph = Graph::new();
    let (tx, _flowing) = mpsc::channel(8);
    let mut screen = Screen::new(
        EventQueue::new(tx, CancellationToken::new()),
        Default::default(),
    );
    let (source, _released) = host_screen();
    screen.set_share(Some(source), 1);
    let steps = screen.reconcile(&graph.host(false)).await;
    assert!(steps.reports.is_empty());
    assert!(screen.sharing());
}

#[tokio::test]
async fn an_unannounced_share_fails_after_its_answer() {
    let graph = Graph::new();
    let (mut screen, mut events) = sharing();
    let (source, released) = host_screen();
    let now = Instant::now();
    screen.transport_connected(true, now);
    publish(&mut screen, &mut events, &graph, &source, 1).await;
    drop(source);
    screen.answered(now);
    assert!(!screen.unannounced_at(now));
    assert!(screen.unannounced_at(now + crate::publication::CONFIRM_TIMEOUT));

    let steps = screen.unannounced(true);
    assert_eq!(ended(&steps), Some((ScreenShareEnd::Failed, 1)));
    assert!(released.load(Ordering::Acquire));
    assert!(!screen.unannounced_at(now + 10 * crate::publication::CONFIRM_TIMEOUT));
}

#[tokio::test]
async fn a_capture_whose_source_runs_out_tells_its_end() {
    crate::init_gstreamer().unwrap();
    let (tx, mut told) = mpsc::channel(8);
    let events = EventQueue::new(tx, CancellationToken::new());
    let source = gst::ElementFactory::make("videotestsrc")
        .property("is-live", true)
        .property("num-buffers", 3i32)
        .build()
        .unwrap();
    let capture =
        ScreenCapture::open(source, "I420", events, 4, Arc::new(AtomicBool::new(false))).unwrap();
    let event = tokio::time::timeout(Duration::from_secs(3), told.recv())
        .await
        .expect("the end within 3 s")
        .expect("the events go on");
    assert!(matches!(event, Event::ScreenEnded(4)));
    assert!(capture.flowed(), "it gave frames before it ended");
}

#[tokio::test]
async fn a_screen_saying_its_pixels_arent_square_is_taken_as_square() {
    crate::init_gstreamer().unwrap();
    let (tx, mut told) = mpsc::channel(8);
    let events = EventQueue::new(tx, CancellationToken::new());
    // KWin's screen-cast caps (2026-12-02): an unset aspect, a variable rate.
    let source = gst::parse::bin_from_description(
        "videotestsrc is-live=true ! capsfilter caps=\"video/x-raw,format=BGRA,width=2560,\
         height=1406,framerate=0/1,max-framerate=4127/25,pixel-aspect-ratio=1/2147483647\"",
        true,
    )
    .unwrap();
    let capture = ScreenCapture::open(
        source.upcast(),
        "I420",
        events,
        1,
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while !capture.flowed() {
        assert!(std::time::Instant::now() < deadline, "no frame within 3 s");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // A scaler that can't size the picture still lets frames by, and posts an error on the bus.
    assert!(
        !matches!(
            told.try_recv(),
            Ok(Event::Failure(..) | Event::ScreenCaptureFailed { .. })
        ),
        "unexpected pipeline error"
    );
}

#[tokio::test]
async fn screen_open_cancellation_teardown_and_overflow_return_source_to_null() {
    crate::init_gstreamer().unwrap();

    // 1. Dropping an unconsumed queued Event::ScreenOpened returns the capture to Null and
    //    releases the host screen.
    let src1 = gst::ElementFactory::make("videotestsrc")
        .property("is-live", true)
        .build()
        .unwrap();
    let (tx1, _rx1) = mpsc::channel(8);
    let capture1 = ScreenCapture::open(
        src1.clone(),
        "I420",
        EventQueue::new(tx1, CancellationToken::new()),
        1,
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert_eq!(src1.current_state(), gst::State::Playing);
    let (host1, released1) = host_screen();
    let queued = Event::ScreenOpened(OpenedScreen {
        serial: 1,
        result: Ok(capture1),
        source: host1,
    });
    drop(queued);
    assert_eq!(src1.current_state(), gst::State::Null);
    assert!(released1.load(Ordering::Acquire));

    // 2. Pushing ScreenOpened into a full EventQueue cancels overflow, returns capture to Null,
    //    and releases the host screen.
    let (tx, _rx) = mpsc::channel(1);
    tx.try_send(Event::LatencyChanged).unwrap();
    let overflow = CancellationToken::new();
    let queue = EventQueue::new(tx, overflow.clone());
    let src2 = gst::ElementFactory::make("videotestsrc")
        .property("is-live", true)
        .build()
        .unwrap();
    let capture2 = ScreenCapture::open(
        src2.clone(),
        "I420",
        queue.clone(),
        2,
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert_eq!(src2.current_state(), gst::State::Playing);
    let (host2, released2) = host_screen();
    queue.push(Event::ScreenOpened(OpenedScreen {
        serial: 2,
        result: Ok(capture2),
        source: host2,
    }));
    assert!(overflow.is_cancelled());
    assert_eq!(src2.current_state(), gst::State::Null);
    assert!(released2.load(Ordering::Acquire));

    // 3. Cancellation after successful open before finish_open consumption returns source to Null
    //    and releases the host screen.
    let graph = Graph::new();
    let (mut screen, mut events) = sharing();
    let src3 = gst::ElementFactory::make("videotestsrc")
        .property("is-live", true)
        .build()
        .unwrap();
    let released3 = Arc::new(AtomicBool::new(false));
    let flag3 = Arc::clone(&released3);
    let source: Arc<dyn ScreenSource> =
        Arc::new(HostScreen::from_element(src3.clone(), move || {
            flag3.store(true, Ordering::Release);
        }));
    screen.set_share(Some(source), 1);
    screen.reconcile(&graph.host(true)).await;
    let opened = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("ScreenOpened within 3 s")
        .expect("event channel open");
    let Event::ScreenOpened(opened) = opened else {
        panic!("expected Event::ScreenOpened");
    };
    assert_eq!(src3.current_state(), gst::State::Playing);
    screen.set_share(None, 2);
    screen.reconcile(&graph.host(true)).await;
    let late = screen.finish_open(opened, &graph.host(true));
    assert!(!late.offer && late.reports.is_empty());
    let deadline = Instant::now() + Duration::from_secs(3);
    while src3.current_state() != gst::State::Null || !released3.load(Ordering::Acquire) {
        assert!(
            Instant::now() < deadline,
            "screen source did not return to Null and release"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn screen_eos_and_error_before_opened_completion_are_preserved_by_serial() {
    let graph = Graph::new();

    // 1. EOS arriving before ScreenOpened ends the share cleanly as Ended and releases the source.
    let (mut screen, mut events) = sharing();
    let src1 = gst::ElementFactory::make("videotestsrc")
        .property("is-live", true)
        .build()
        .unwrap();
    let released1 = Arc::new(AtomicBool::new(false));
    let flag1 = Arc::clone(&released1);
    let host1: Arc<dyn ScreenSource> =
        Arc::new(HostScreen::from_element(src1.clone(), move || {
            flag1.store(true, Ordering::Release);
        }));
    screen.set_share(Some(host1), 1);
    screen.reconcile(&graph.host(true)).await;
    let Event::ScreenOpened(opened) = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("ScreenOpened within 3 s")
        .expect("events open")
    else {
        panic!("expected ScreenOpened");
    };
    // Deliver EOS before finish_open consumes ScreenOpened: retained on PendingOpen.
    assert!(screen.source_ended(opened.serial, true).is_none());
    let steps = screen.finish_open(opened, &graph.host(true));
    assert_eq!(ended(&steps), Some((ScreenShareEnd::Ended, 1)));
    assert!(!screen.sharing());
    assert!(screen.capture.is_none());
    let deadline = Instant::now() + Duration::from_secs(3);
    while src1.current_state() != gst::State::Null || !released1.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "screen source did not release");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // 2. Capture error arriving before ScreenOpened fails the share (without frames) and releases.
    let (mut screen, mut events) = sharing();
    let src2 = gst::ElementFactory::make("videotestsrc")
        .property("is-live", true)
        .build()
        .unwrap();
    let released2 = Arc::new(AtomicBool::new(false));
    let flag2 = Arc::clone(&released2);
    let host2: Arc<dyn ScreenSource> =
        Arc::new(HostScreen::from_element(src2.clone(), move || {
            flag2.store(true, Ordering::Release);
        }));
    screen.set_share(Some(host2), 2);
    screen.reconcile(&graph.host(true)).await;
    let Event::ScreenOpened(opened) = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("ScreenOpened within 3 s")
        .expect("events open")
    else {
        panic!("expected ScreenOpened");
    };
    // Retained until finish_open; even if opened capture already produced a frame, flowed=true maps
    // to Ended and flowed=false on a non-flowed capture maps to Failed.
    assert!(screen.capture_failed(opened.serial, false, true).is_none());
    let expected = if opened.result.as_ref().is_ok_and(ScreenCapture::flowed) {
        ScreenShareEnd::Ended
    } else {
        ScreenShareEnd::Failed
    };
    let steps = screen.finish_open(opened, &graph.host(true));
    assert_eq!(ended(&steps), Some((expected, 2)));
    assert!(!screen.sharing());
    let deadline = Instant::now() + Duration::from_secs(3);
    while src2.current_state() != gst::State::Null || !released2.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "screen source did not release");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // 3. Cancellation after pre-completion EOS discards the retained terminal state cleanly.
    let (mut screen, mut events) = sharing();
    let (host3, released3) = host_screen();
    screen.set_share(Some(host3), 3);
    screen.reconcile(&graph.host(true)).await;
    let Event::ScreenOpened(opened) = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("ScreenOpened within 3 s")
        .expect("events open")
    else {
        panic!("expected ScreenOpened");
    };
    assert!(screen.source_ended(opened.serial, true).is_none());
    screen.set_share(None, 4);
    screen.reconcile(&graph.host(true)).await;
    let late = screen.finish_open(opened, &graph.host(true));
    assert!(late.reports.is_empty() && !late.offer);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !released3.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "canceled source did not release");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
