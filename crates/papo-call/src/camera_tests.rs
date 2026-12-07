//! The camera's own decisions on a real graph with an unnegotiated peer: what is attached, what is
//! offered, and when the network may suspend a publication or it fails unannounced. Negotiated
//! publication is `tests/camera.rs`'s and the SFU proof's.

use super::*;
use crate::send_rate::VideoTarget as RateTarget;
use crate::{pipeline::element, synthetic_camera::synthetic_camera};
use crate::{platform::MediaDevices, publication::CONFIRM_TIMEOUT};
use gst::prelude::*;
use papo_sdk::{Uuid, VideoDestinationId, VideoKind, VideoTarget};
use std::{
    any::Any,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

struct Synthetic;

impl MediaDevices for Synthetic {
    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        synthetic_camera()
    }
}

/// A destination only another engine could fill.
struct Elsewhere;

impl VideoDestination for Elsewhere {
    fn id(&self) -> VideoDestinationId {
        VideoDestinationId::from_raw(7)
    }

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

fn shown() -> Arc<dyn VideoDestination> {
    Arc::new(CpuVideoDestination::new(
        VideoDestinationId::from_raw(1),
        VideoTarget {
            participant: Uuid::nil(),
            kind: VideoKind::Camera,
        },
    ))
}

fn camera() -> (Camera, mpsc::Receiver<Event>) {
    let (tx, flowing) = mpsc::channel(8);
    let events = EventQueue::new(tx, CancellationToken::new());
    let mut camera = Camera::new(&InitialMediaSettings::default(), events, Default::default());
    camera.set_codec(Codec::Vp8);
    (camera, flowing)
}

/// Reconciles `camera` and completes any off-loop device open it started.
async fn reconcile_open(
    camera: &mut Camera,
    events: &mut mpsc::Receiver<Event>,
    host: &Host<'_>,
) -> Steps {
    let mut steps = camera.reconcile(host).await;
    while camera.opening.is_some() {
        let event = tokio::time::timeout(Duration::from_secs(3), events.recv())
            .await
            .expect("the camera open within 3 s")
            .expect("events open");
        match event {
            Event::CameraOpened(opened) => {
                let opened_steps = camera.finish_open(opened, host);
                steps.reports.extend(opened_steps.reports);
                steps.offer |= opened_steps.offer;
                let after = camera.reconcile(host).await;
                steps.reports.extend(after.reports);
                steps.offer |= after.offer;
            }
            _ => panic!("expected Event::CameraOpened while opening"),
        }
    }
    steps
}

/// The watch of the next capture attached to the line saw its first frame, within 3 s.
async fn first_frame(events: &mut mpsc::Receiver<Event>) -> u64 {
    let event = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("the first frame within 3 s");
    match event {
        Some(Event::CameraFlowing(watch)) => watch,
        _ => panic!("expected the camera's first frame"),
    }
}

fn publishing(camera: &Camera) -> bool {
    camera
        .capture
        .as_ref()
        .is_some_and(|open| open.capture.publishing())
}

#[tokio::test]
async fn publication_offers_after_the_first_frame_and_not_for_a_stale_one() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    camera.set_publish(true, 1);
    assert!(
        !reconcile_open(&mut camera, &mut events, &graph.host(true))
            .await
            .offer
    );
    assert!(publishing(&camera));
    let first = first_frame(&mut events).await;

    // Off and on again before that frame was handled: it belongs to the earlier capture. (The
    // next capture's first frame needs a negotiated line: unnegotiated, the first one parks at
    // the peer and holds the encoder.)
    camera.set_publish(false, 2);
    camera.reconcile(&graph.host(true)).await;
    camera.set_publish(true, 3);
    assert!(
        !reconcile_open(&mut camera, &mut events, &graph.host(true))
            .await
            .offer
    );
    assert!(!camera.frames_flowing(first));
    assert!(!camera.first_frame_timed_out(first));
    assert!(!camera.reconcile(&graph.host(true)).await.offer);
}

#[tokio::test]
async fn turning_off_stops_sending_at_once_and_offers_once_an_offer_is_allowed() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    camera.set_preview(Some(shown()));
    camera.set_publish(true, 1);
    reconcile_open(&mut camera, &mut events, &graph.host(true)).await;
    let watch = first_frame(&mut events).await;
    assert!(camera.frames_flowing(watch));
    assert!(camera.reconcile(&graph.host(true)).await.offer);
    assert!(publishing(&camera));

    // The answer to that offer is still awaited.
    camera.set_publish(false, 2);
    let steps = camera.reconcile(&graph.host(false)).await;
    assert!(!steps.offer);
    assert!(!publishing(&camera));
    assert!(camera.capture.is_some(), "the preview keeps the capture");

    assert!(camera.reconcile(&graph.host(true)).await.offer);
    assert!(!camera.reconcile(&graph.host(true)).await.offer);
}

#[tokio::test]
async fn a_preview_this_engine_cannot_fill_leaves_the_camera_closed() {
    let graph = Graph::new();
    let (mut camera, _events) = camera();
    camera.set_preview(Some(Arc::new(Elsewhere)));
    let steps = camera.reconcile(&graph.host(false)).await;
    assert!(camera.capture.is_none());
    assert!(steps.reports.is_empty());
}

#[tokio::test]
async fn a_camera_turned_off_while_suspended_for_bandwidth_sends_again_when_turned_on() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    camera.set_publish(true, 1);
    reconcile_open(&mut camera, &mut events, &graph.host(true)).await;
    let watch = first_frame(&mut events).await;
    assert!(camera.frames_flowing(watch));
    assert!(camera.reconcile(&graph.host(true)).await.offer);
    camera.announced(true, Instant::now());
    assert!(camera.apply(crate::send_rate::VideoTarget::Suspended));
    camera.reconcile(&graph.host(true)).await;
    assert!(camera.suspended());
    assert!(!publishing(&camera));

    camera.set_publish(false, 2);
    camera.reconcile(&graph.host(true)).await;
    camera.set_publish(true, 3);
    reconcile_open(&mut camera, &mut events, &graph.host(true)).await;
    assert!(
        !camera.suspended(),
        "the suspension was the earlier publication's"
    );
    assert!(publishing(&camera));
}

/// Publishes `camera` as request `request`: its first frame out and its offer asked for, the
/// server not yet heard from.
async fn publish(
    camera: &mut Camera,
    events: &mut mpsc::Receiver<Event>,
    graph: &Graph,
    request: u64,
) {
    camera.set_publish(true, request);
    reconcile_open(camera, events, &graph.host(true)).await;
    let watch = first_frame(events).await;
    assert!(camera.frames_flowing(watch));
    assert!(camera.reconcile(&graph.host(true)).await.offer);
}

#[tokio::test]
async fn the_network_suspends_a_publication_only_once_the_server_announces_it() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    publish(&mut camera, &mut events, &graph, 1).await;

    assert!(!camera.apply(RateTarget::Suspended));
    assert!(
        !camera.suspended(),
        "unannounced: its packets must reach the server"
    );
    assert!(!camera.received());

    camera.announced(true, Instant::now());
    assert!(camera.received());
    assert!(camera.apply(RateTarget::Suspended));
    assert!(camera.suspended());
}

#[tokio::test]
async fn an_announcement_belongs_to_the_publication_it_was_made_for() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    publish(&mut camera, &mut events, &graph, 1).await;
    camera.announced(true, Instant::now());

    // Off (offered), then on again: the server hasn't yet withdrawn the earlier announcement.
    camera.set_publish(false, 2);
    assert!(camera.reconcile(&graph.host(true)).await.offer);
    assert!(!camera.received(), "stopping forgets what the server said");
    camera.set_publish(true, 3);
    camera.reconcile(&graph.host(true)).await;
    assert!(!camera.apply(RateTarget::Suspended));
}

#[tokio::test]
async fn an_unannounced_publication_fails_from_the_answer_to_its_offer() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    let before = Instant::now();
    camera.transport_connected(true, before);
    // An answer before anything was published starts nothing.
    camera.answered(before);
    publish(&mut camera, &mut events, &graph, 1).await;
    assert!(!camera.unannounced_at(before + 10 * CONFIRM_TIMEOUT));

    let answered = Instant::now();
    camera.answered(answered);
    // A later answer (another renegotiation) doesn't move the deadline.
    camera.answered(answered + CONFIRM_TIMEOUT / 2);
    assert!(!camera.unannounced_at(answered + CONFIRM_TIMEOUT - Duration::from_millis(1)));
    assert!(camera.unannounced_at(answered + CONFIRM_TIMEOUT));

    let steps = camera.failed(None, true);
    assert!(steps.reports.iter().any(|report| matches!(
        report,
        MediaReportKind::CameraFailed {
            failure: CameraFailure::Unavailable,
            request: 1
        }
    )));
    assert!(!camera.unannounced_at(answered + 10 * CONFIRM_TIMEOUT));
}

#[tokio::test]
async fn an_announced_publication_has_no_deadline() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    publish(&mut camera, &mut events, &graph, 1).await;
    let answered = Instant::now();
    camera.transport_connected(true, answered);
    camera.answered(answered);
    camera.announced(true, Instant::now());
    assert!(!camera.unannounced_at(answered + 10 * CONFIRM_TIMEOUT));
}

#[tokio::test]
async fn the_deadline_counts_only_connected_time_and_starts_over_on_reconnecting() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    publish(&mut camera, &mut events, &graph, 1).await;
    let answered = Instant::now();
    // Answered before the transport connected: nothing runs yet.
    camera.answered(answered);
    assert!(!camera.unannounced_at(answered + 10 * CONFIRM_TIMEOUT));

    let connected = answered + CONFIRM_TIMEOUT;
    camera.transport_connected(true, connected);
    assert!(!camera.unannounced_at(connected + CONFIRM_TIMEOUT / 2));
    // Dropped and back: the time starts over.
    camera.transport_connected(false, connected + CONFIRM_TIMEOUT / 2);
    let back = connected + CONFIRM_TIMEOUT;
    camera.transport_connected(true, back);
    assert!(!camera.unannounced_at(back + CONFIRM_TIMEOUT - Duration::from_millis(1)));
    assert!(camera.unannounced_at(back + CONFIRM_TIMEOUT));
}

#[tokio::test]
async fn a_withdrawal_nobody_asked_for_waits_for_the_next_announcement_with_a_deadline() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    let now = Instant::now();
    camera.transport_connected(true, now);
    publish(&mut camera, &mut events, &graph, 1).await;
    camera.announced(true, now);
    // Still published, the server says it no longer has it.
    camera.announced(false, now);
    assert!(!camera.apply(RateTarget::Suspended), "unconfirmed again");
    assert!(camera.unannounced_at(now + CONFIRM_TIMEOUT));
}

#[tokio::test]
async fn a_camera_failing_while_an_answer_is_awaited_keeps_what_the_server_said() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    let now = Instant::now();
    camera.transport_connected(true, now);
    publish(&mut camera, &mut events, &graph, 1).await;
    camera.announced(true, now);
    // An answer is awaited: nothing can be offered, so the server still has the publication.
    camera.failed(None, false);
    camera.set_publish(true, 2);
    assert!(
        camera.received(),
        "an immediate re-enable isn't left waiting for it again"
    );
    // Once offered, the stop is the server's to withdraw: what it said goes with it.
    camera.set_publish(false, 3);
    assert!(camera.reconcile(&graph.host(true)).await.offer);
    assert!(!camera.received());
}

#[tokio::test]
async fn an_unannounced_camera_failing_while_an_answer_is_awaited_fails_once() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    let now = Instant::now();
    camera.transport_connected(true, now);
    publish(&mut camera, &mut events, &graph, 1).await;
    camera.answered(now);
    let late = now + CONFIRM_TIMEOUT;
    assert!(camera.unannounced_at(late));
    // An answer is awaited: the publication stays the server's until it comes.
    camera.failed(None, false);
    assert!(
        !camera.unannounced_at(late + CONFIRM_TIMEOUT),
        "the next tick reports no second failure"
    );
    // A re-enable before the answer waits from its own answer, not the old deadline.
    camera.set_publish(true, 2);
    assert!(!camera.unannounced_at(late + CONFIRM_TIMEOUT));
    let answered = late + CONFIRM_TIMEOUT;
    camera.answered(answered);
    assert!(!camera.unannounced_at(answered + CONFIRM_TIMEOUT - Duration::from_millis(1)));
    assert!(camera.unannounced_at(answered + CONFIRM_TIMEOUT));
}

#[tokio::test]
async fn cancelling_camera_before_off_loop_open_completes_discards_it_cleanly() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    camera.set_publish(true, 1);
    // Starts the off-loop open without blocking.
    let steps = camera.reconcile(&graph.host(true)).await;
    assert!(!steps.offer);
    assert!(camera.opening.is_some());
    assert!(camera.capture.is_none());

    // Turning off cancels the pending open immediately.
    camera.set_publish(false, 2);
    let steps = camera.reconcile(&graph.host(true)).await;
    assert!(!steps.offer);
    assert!(camera.opening.is_none());
    assert!(camera.capture.is_none());
    // Even if a stale CameraOpened raced before cancellation took effect, finish_open ignores it.
    while let Ok(Event::CameraOpened(opened)) = events.try_recv() {
        let late = camera.finish_open(opened, &graph.host(true));
        assert!(!late.offer);
        assert!(late.reports.is_empty());
    }
    assert!(camera.capture.is_none());
}

#[tokio::test]
async fn encoder_runtime_failure_recovers_in_line_once_then_fails_cleanly() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    publish(&mut camera, &mut events, &graph, 1).await;
    camera.announced(true, Instant::now());

    // Locate the encoder element on the graph that belongs to the camera's send line.
    let encoder = graph
        .graph
        .iterate_elements()
        .into_iter()
        .flatten()
        .find(|el| camera.publication.owns_encoder(el.upcast_ref()))
        .expect("camera send line has an encoder");
    let first_recovery = camera
        .failed_source(&graph.graph, encoder.upcast_ref(), None, true)
        .await;
    assert!(!first_recovery.offer, "in-line recovery never renegotiates");
    assert!(first_recovery.reports.is_empty());
    assert!(camera.published());
    assert!(camera.received());
    assert!(publishing(&camera));

    // A second runtime failure exhausts the bounded recovery budget and fails cleanly.
    let recovered_encoder = graph
        .graph
        .iterate_elements()
        .into_iter()
        .flatten()
        .find(|el| camera.publication.owns_encoder(el.upcast_ref()))
        .expect("recovered line has a new encoder");
    let second_failure = camera
        .failed_source(&graph.graph, recovered_encoder.upcast_ref(), None, true)
        .await;
    assert!(second_failure.offer);
    assert!(second_failure.reports.iter().any(|report| matches!(
        report,
        MediaReportKind::CameraFailed {
            failure: CameraFailure::Unavailable,
            request: 1
        }
    )));
    assert!(!camera.published());

    // Turning the camera back on rebuilds the broken chain on the same negotiated line.
    camera.set_publish(true, 2);
    reconcile_open(&mut camera, &mut events, &graph.host(true)).await;
    assert!(publishing(&camera));
}

#[tokio::test]
async fn cancellation_after_open_before_consumption_returns_source_to_null() {
    struct TrackingDevices {
        opened: Arc<Mutex<Vec<gst::Element>>>,
    }
    impl MediaDevices for TrackingDevices {
        fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
            let src = synthetic_camera()?;
            self.opened.lock().unwrap().push(src.clone());
            Some(src)
        }
    }

    let graph = Graph::new();
    let devices = TrackingDevices {
        opened: Arc::new(Mutex::new(Vec::new())),
    };
    let (mut camera, mut events) = camera();
    let host = Host {
        graph: &graph.graph,
        peer: &graph.peer,
        devices: &devices,
        negotiated: true,
        introduction: std::cell::Cell::new(true),
        avoid_ssrcs: &[],
    };

    // Start async open and wait for the worker to finish opening and starting the capture.
    camera.set_publish(true, 1);
    camera.reconcile(&host).await;
    let opened = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("CameraOpened within 3 s")
        .expect("event channel open");
    let Event::CameraOpened(opened) = opened else {
        panic!("expected Event::CameraOpened");
    };
    let source = devices.opened.lock().unwrap()[0].clone();
    assert_eq!(source.current_state(), gst::State::Playing);

    // Cancel before the completion event is consumed.
    camera.set_publish(false, 2);
    camera.reconcile(&host).await;
    assert!(camera.opening.is_none());

    // Consuming the stale completion discards it off-loop and returns the element to Null.
    let late = camera.finish_open(opened, &host);
    assert!(!late.offer && late.reports.is_empty());
    let deadline = Instant::now() + Duration::from_secs(3);
    while source.current_state() != gst::State::Null {
        assert!(Instant::now() < deadline, "source did not return to Null");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn dropped_queued_camera_opened_and_full_queue_return_source_to_null_and_cancel_overflow() {
    struct TrackingDevices {
        opened: Arc<Mutex<Vec<gst::Element>>>,
    }
    impl MediaDevices for TrackingDevices {
        fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
            let src = synthetic_camera()?;
            self.opened.lock().unwrap().push(src.clone());
            Some(src)
        }
    }

    // 1. Engine teardown dropping an unconsumed queued Event::CameraOpened returns it to Null.
    let graph = Graph::new();
    let devices = TrackingDevices {
        opened: Arc::new(Mutex::new(Vec::new())),
    };
    let (mut camera, mut events) = camera();
    let host = Host {
        graph: &graph.graph,
        peer: &graph.peer,
        devices: &devices,
        negotiated: true,
        introduction: std::cell::Cell::new(true),
        avoid_ssrcs: &[],
    };
    camera.set_publish(true, 1);
    camera.reconcile(&host).await;
    let queued = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("CameraOpened within 3 s")
        .expect("event channel open");
    let source1 = devices.opened.lock().unwrap()[0].clone();
    assert_eq!(source1.current_state(), gst::State::Playing);
    drop(queued);
    assert_eq!(
        source1.current_state(),
        gst::State::Null,
        "dropping unconsumed CameraOpened must return opened capture to Null"
    );

    // 2. Full event queue cancels overflow token and returns the opened READY source to Null.
    let (tx, _rx) = mpsc::channel(1);
    tx.try_send(Event::LatencyChanged).unwrap();
    let overflow = CancellationToken::new();
    let mut full_cam = Camera::new(
        &InitialMediaSettings::default(),
        EventQueue::new(tx, overflow.clone()),
        Default::default(),
    );
    full_cam.set_codec(Codec::Vp8);
    full_cam.set_publish(true, 1);
    full_cam.reconcile(&host).await;
    let deadline = Instant::now() + Duration::from_secs(3);
    while !overflow.is_cancelled() {
        assert!(
            Instant::now() < deadline,
            "overflow token was not cancelled"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let source2 = devices.opened.lock().unwrap()[1].clone();
    while source2.current_state() != gst::State::Null {
        assert!(
            Instant::now() < deadline,
            "source opened against full queue did not return to Null"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn camera_error_before_opened_completion_fails_preview_only_camera_and_cancels_cleanly() {
    struct TrackingDevices {
        opened: Arc<Mutex<Vec<gst::Element>>>,
    }
    impl MediaDevices for TrackingDevices {
        fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
            let src = synthetic_camera()?;
            self.opened.lock().unwrap().push(src.clone());
            Some(src)
        }
    }

    let graph = Graph::new();
    let devices = TrackingDevices {
        opened: Arc::new(Mutex::new(Vec::new())),
    };
    let host = Host {
        graph: &graph.graph,
        peer: &graph.peer,
        devices: &devices,
        negotiated: true,
        introduction: std::cell::Cell::new(true),
        avoid_ssrcs: &[],
    };

    // 1. Preview-only camera: error arrives before CameraOpened -> fails cleanly as Busy,
    //    never reports Active, returns capture to Null, and stays failed on reconcile.
    let (mut cam, mut events) = camera();
    cam.set_preview(Some(shown()));
    cam.reconcile(&host).await;
    let Event::CameraOpened(opened) = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("CameraOpened within 3 s")
        .expect("events open")
    else {
        panic!("expected CameraOpened");
    };
    let src1 = devices.opened.lock().unwrap()[0].clone();
    assert!(
        cam.capture_failed(opened.serial, CameraFailure::Busy, true)
            .is_none()
    );
    let steps = cam.finish_open(opened, &host);
    assert!(!steps.offer);
    assert!(
        steps
            .reports
            .iter()
            .any(|r| matches!(r, MediaReportKind::CameraCapture(CaptureState::Unavailable)))
    );
    assert!(steps.reports.iter().any(|r| matches!(
        r,
        MediaReportKind::CameraFailed {
            failure: CameraFailure::Busy,
            ..
        }
    )));
    assert!(
        !steps
            .reports
            .iter()
            .any(|r| matches!(r, MediaReportKind::CameraCapture(CaptureState::Active)))
    );
    assert!(cam.capture.is_none());
    let after = cam.reconcile(&host).await;
    assert!(after.reports.is_empty() && cam.opening.is_none());
    let deadline = Instant::now() + Duration::from_secs(3);
    while src1.current_state() != gst::State::Null {
        assert!(
            Instant::now() < deadline,
            "failed preview capture did not return to Null"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // 2. Canceling preview after a pre-completion error discards the retained failure cleanly.
    let (mut cam, mut events) = camera();
    cam.set_preview(Some(shown()));
    cam.reconcile(&host).await;
    let Event::CameraOpened(opened) = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("CameraOpened within 3 s")
        .expect("events open")
    else {
        panic!("expected CameraOpened");
    };
    assert!(
        cam.capture_failed(opened.serial, CameraFailure::Busy, true)
            .is_none()
    );
    cam.set_preview(None);
    cam.reconcile(&host).await;
    let late = cam.finish_open(opened, &host);
    assert!(late.reports.is_empty() && !late.offer);
}
