//! Fault-injection proofs through the negotiated native factory and its actual GStreamer graph.

use super::*;
use papo_sdk::MediaFatalError;

struct PanickingMicrophone {
    speaker: gst::Element,
}

impl MediaDevices for PanickingMicrophone {
    fn speaker(&self) -> Option<gst::Element> {
        Some(self.speaker.clone())
    }

    fn microphone(&self) -> Option<gst::Element> {
        panic!("injected host microphone callback unwind")
    }
}

async fn fatal(engine: &mut NegotiatedEngine) {
    tokio::time::timeout(PATIENCE, async {
        while let Some(report) = engine.reports.recv().await {
            match report.kind {
                MediaReportKind::Fatal(reason) => {
                    assert_eq!(reason, MediaFatalError::Internal);
                    return;
                }
                MediaReportKind::Drained => panic!("drain preceded failure"),
                _ => {}
            }
        }
        panic!("native report stream ended without terminal failure");
    })
    .await
    .expect("native supervisor reported the failure promptly");
}

#[tokio::test]
async fn host_callback_unwind_drains_the_graph_and_waits_for_held_capture() {
    init_gstreamer().unwrap();
    let speaker = gst::ElementFactory::make("fakesink")
        .property("sync", false)
        .property("async", false)
        .build()
        .unwrap();
    let mut engine = NegotiatedEngine::start(Arc::new(PanickingMicrophone {
        speaker: speaker.clone(),
    }))
    .await;
    assert_eq!(speaker.current_state(), gst::State::Playing);
    let (mut blocker, screen, releases) = blocking_host_screen();
    engine.send(MediaCommand::SetScreenShare {
        source: Some(screen),
        request: 1,
    });
    blocker.wait_blocked_in_ready_to_paused().await;
    engine.send(MediaCommand::SetMuted { muted: false });
    fatal(&mut engine).await;
    assert!(
        engine
            .reports_within(Duration::from_millis(100))
            .await
            .is_empty()
    );
    assert_eq!(blocker.filesrc.current_state(), gst::State::Ready);
    assert_eq!(releases.load(Ordering::Acquire), 0);
    blocker.release_latch(true);
    engine
        .next(|report| matches!(report, MediaReportKind::Drained))
        .await;
    assert_eq!(releases.load(Ordering::Acquire), 1);
    assert_eq!(speaker.current_state(), gst::State::Null);
    assert_eq!(blocker.filesrc.current_state(), gst::State::Null);
    assert!(engine.reports.recv().await.is_none(), "exactly one Drained");
}

#[tokio::test]
async fn stale_capture_disposer_unwind_reports_fatal_and_withholds_unproven_release() {
    let mut engine = NegotiatedEngine::start(Arc::new(TestDevices::new(vec![]))).await;
    let (mut blocker, element) = BlockingSource::new();
    let src = blocker.filesrc.clone();
    let releases = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&releases);
    let screen = Arc::new(HostScreen::from_element(element, move || {
        assert_eq!(src.current_state(), gst::State::Null);
        observed.fetch_add(1, Ordering::AcqRel);
        panic!("injected host screen disposal unwind");
    }));
    engine.send(MediaCommand::SetScreenShare {
        source: Some(screen),
        request: 1,
    });
    blocker.wait_blocked_in_ready_to_paused().await;
    engine.lease.stop();
    // The engine has returned the parent graph to Null; the off-loop stale result and host
    // release still belong to this attempt.
    assert!(
        engine
            .reports_within(Duration::from_millis(100))
            .await
            .iter()
            .all(|report| !matches!(report, MediaReportKind::Drained | MediaReportKind::Fatal(_)))
    );
    blocker.release_latch(true);
    fatal(&mut engine).await;
    assert_eq!(releases.load(Ordering::Acquire), 1);
    assert_eq!(blocker.filesrc.current_state(), gst::State::Null);
    assert!(
        tokio::time::timeout(PATIENCE, engine.reports.recv())
            .await
            .unwrap()
            .is_none(),
        "a panicking host release cannot attest completion"
    );
}

#[tokio::test]
async fn capture_opener_unwind_ends_the_attempt_even_if_another_child_is_blocked() {
    let (mut blocker, camera) = BlockingSource::new();
    let mut engine = NegotiatedEngine::start(Arc::new(TestDevices::new(vec![camera]))).await;
    engine.send(MediaCommand::SetCamera {
        on: true,
        request: 1,
    });
    blocker.wait_blocked_in_ready_to_paused().await;
    let source = synthetic_camera().unwrap();
    source.set_property("name", "papo-test-unwind-after-screen-open");
    let releases = Arc::new(AtomicUsize::new(0));
    let observed = releases.clone();
    let screen = HostScreen::from_element(source.clone(), move || {
        observed.fetch_add(1, Ordering::AcqRel);
    });
    engine.send(MediaCommand::SetScreenShare {
        source: Some(Arc::new(screen)),
        request: 1,
    });
    fatal(&mut engine).await;
    assert_eq!(blocker.filesrc.current_state(), gst::State::Ready);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), engine.reports.recv())
            .await
            .is_err(),
        "the supervisor retained the held child"
    );
    blocker.release_latch(true);
    assert!(
        tokio::time::timeout(PATIENCE, engine.reports.recv())
            .await
            .unwrap()
            .is_none(),
        "unwound capture work did not attest all of its resources"
    );
    assert_eq!(source.current_state(), gst::State::Null);
    assert_eq!(releases.load(Ordering::Acquire), 1);
    assert_eq!(blocker.filesrc.current_state(), gst::State::Null);
}

#[tokio::test]
async fn unclassified_engine_unwind_attempts_release_even_when_host_revoke_panics() {
    struct Destination(AtomicUsize);
    impl VideoDestination for Destination {
        fn id(&self) -> VideoDestinationId {
            VideoDestinationId::from_raw(1)
        }
        fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
            panic!("injected destination downcast unwind")
        }
        fn revoke(&self) {
            self.0.fetch_add(1, Ordering::AcqRel);
            panic!("injected destination release unwind")
        }
    }
    init_gstreamer().unwrap();
    let speaker = gst::ElementFactory::make("fakesink")
        .property("sync", false)
        .property("async", false)
        .build()
        .unwrap();
    let mut engine = NegotiatedEngine::start(Arc::new(PanickingMicrophone {
        speaker: speaker.clone(),
    }))
    .await;
    assert_eq!(speaker.current_state(), gst::State::Playing);
    let dst = Arc::new(Destination(AtomicUsize::new(0)));
    engine.send(MediaCommand::SetVideoSlotPlan {
        revision: 1,
        slots: vec![papo_sdk::VideoSlotBinding {
            track_id: "remote".into(),
            participant: Uuid::nil(),
            kind: VideoKind::Camera,
            fence: Some(papo_sdk::VideoRouteFence { assignment_id: 1 }),
            destination: Some(dst.clone()),
        }],
    });
    engine.send(MediaCommand::SetLocalPreview {
        destination: Some(dst.clone()),
    });
    fatal(&mut engine).await;
    assert!(
        tokio::time::timeout(PATIENCE, engine.reports.recv())
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        dst.0.load(Ordering::Acquire),
        1,
        "engine attempted explicit revoke"
    );
    assert_eq!(
        speaker.current_state(),
        gst::State::Null,
        "fallback still stopped the graph"
    );
}
