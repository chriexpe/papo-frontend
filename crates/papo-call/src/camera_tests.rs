//! The camera's own decisions on a real graph with an unnegotiated peer: what is attached and
//! what is offered. Negotiated publication is `tests/camera.rs`'s and the SFU proof's.

use super::*;
use crate::{pipeline::element, synthetic_camera::synthetic_camera};
use gst::prelude::*;
use papo_sdk::{Uuid, VideoDestinationId, VideoKind, VideoTarget};
use std::{any::Any, time::Duration};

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
    let (events, flowing) = mpsc::channel(8);
    let mut camera = Camera::new(&InitialMediaSettings::default(), events);
    camera.set_codec(Codec::Vp8);
    (camera, flowing)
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
    assert!(!camera.reconcile(&graph.host(true)).await.offer);
    assert!(publishing(&camera));
    let first = first_frame(&mut events).await;

    // Off and on again before that frame was handled: it belongs to the earlier capture. (The
    // next capture's first frame needs a negotiated line: unnegotiated, the first one parks at
    // the peer and holds the encoder.)
    camera.set_publish(false, 2);
    camera.reconcile(&graph.host(true)).await;
    camera.set_publish(true, 3);
    assert!(!camera.reconcile(&graph.host(true)).await.offer);
    assert!(!camera.frames_flowing(first));
    assert!(!camera.reconcile(&graph.host(true)).await.offer);
}

#[tokio::test]
async fn turning_off_stops_sending_at_once_and_offers_once_an_offer_is_allowed() {
    let graph = Graph::new();
    let (mut camera, mut events) = camera();
    camera.set_preview(Some(shown()));
    camera.set_publish(true, 1);
    camera.reconcile(&graph.host(true)).await;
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
    camera.reconcile(&graph.host(true)).await;
    let watch = first_frame(&mut events).await;
    assert!(camera.frames_flowing(watch));
    assert!(camera.reconcile(&graph.host(true)).await.offer);
    assert!(camera.apply(crate::send_rate::CameraTarget::Suspended));
    camera.reconcile(&graph.host(true)).await;
    assert!(camera.suspended());
    assert!(!publishing(&camera));

    camera.set_publish(false, 2);
    camera.reconcile(&graph.host(true)).await;
    camera.set_publish(true, 3);
    camera.reconcile(&graph.host(true)).await;
    assert!(
        !camera.suspended(),
        "the suspension was the earlier publication's"
    );
    assert!(publishing(&camera));
}
