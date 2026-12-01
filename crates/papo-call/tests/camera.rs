//! The call's camera through a real engine, on the synthetic camera: the local preview without
//! anyone receiving, sharing one capture with publication, failures and what they leave
//! running, a Test camera giving the camera up to the call, and what the end of the call takes
//! back. Publication to another endpoint is the
//! SFU proof's (`tests/call-sfu`).

mod synthetic_call;

use gst::prelude::*;
use gstreamer as gst;
use papo_call::synthetic_frame_number;
use papo_sdk::{CameraFailure, CaptureState, MediaCommand, MediaReportKind};
use std::{
    sync::{Arc, PoisonError, atomic::AtomicBool},
    time::Duration,
};
use synthetic_call::{Call, Cameras, factory, next_frame, numbers_over, preview, show};

#[tokio::test]
async fn the_preview_shows_live_frames_before_anyone_receives_the_call() {
    let cameras = Arc::new(Cameras::default());
    let mut call = Call::start(&cameras).await;
    let destination = preview(1);

    call.send(show(&destination));
    assert_eq!(call.camera_state().await, CaptureState::Active);
    let first = next_frame(&destination).await;
    assert_eq!(first.size_px(), [640, 360]);
    let first_pts = first.pts_ns().expect("a timestamped frame");
    drop(first);
    let numbers = numbers_over(&destination, Duration::from_secs(1)).await;

    // Fresh frames, in order, at about the camera's rate: never the same one twice.
    assert!(numbers.len() >= 20, "{} frames in 1 s", numbers.len());
    assert!(
        numbers.windows(2).all(|pair| pair[0] < pair[1]),
        "{numbers:?}"
    );
    let last = next_frame(&destination).await;
    assert!(last.pts_ns().expect("a timestamped frame") > first_pts);
    drop(last);
    // A preview alone publishes nothing: no new offer, no camera line.
    let later = call.reports_within(Duration::from_millis(300)).await;
    assert!(
        !later
            .iter()
            .any(|kind| matches!(kind, MediaReportKind::LocalOffer { .. })),
        "{later:?}"
    );
    assert_eq!(cameras.opened(), 1);
    call.drain().await;
}

#[tokio::test]
async fn previews_come_and_go_on_one_capture_shared_with_publication() {
    let cameras = Arc::new(Cameras::default());
    let mut call = Call::start(&cameras).await;
    let (first, second) = (preview(1), preview(2));

    call.send(MediaCommand::SetCamera {
        on: true,
        request: 1,
    });
    assert_eq!(call.camera_state().await, CaptureState::Active);
    call.send(show(&first));
    next_frame(&first).await;

    // Another destination takes over and the first one gets nothing more (revoking it is the
    // SDK's, on rebinding).
    call.send(show(&second));
    next_frame(&second).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _ = first.take();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        first.take().is_none(),
        "a replaced preview still gets frames"
    );

    // Without a preview, publication keeps the camera open; nothing reopened it.
    call.send(MediaCommand::SetLocalPreview { destination: None });
    let quiet = call.reports_within(Duration::from_millis(300)).await;
    assert!(
        !quiet
            .iter()
            .any(|kind| matches!(kind, MediaReportKind::CameraCapture(_))),
        "{quiet:?}"
    );
    let _ = second.take();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(second.take().is_none());
    assert_eq!(cameras.opened(), 1);

    // With neither, the camera closes.
    call.send(MediaCommand::SetCamera {
        on: false,
        request: 2,
    });
    assert_eq!(call.camera_state().await, CaptureState::Inactive);
    assert_eq!(cameras.opened(), 1);
    call.drain().await;
}

#[tokio::test]
async fn a_camera_taken_mid_call_says_so_and_opens_again_only_when_asked() {
    let cameras = Arc::new(Cameras::default());
    let mut call = Call::start(&cameras).await;
    let destination = preview(1);
    call.send(MediaCommand::SetCamera {
        on: true,
        request: 4,
    });
    call.send(show(&destination));
    assert_eq!(call.camera_state().await, CaptureState::Active);
    next_frame(&destination).await;

    cameras.taken_away();
    assert_eq!(call.camera_state().await, CaptureState::Unavailable);
    let failed = call
        .next(|kind| matches!(kind, MediaReportKind::CameraFailed { .. }))
        .await;
    assert!(matches!(
        failed,
        MediaReportKind::CameraFailed {
            failure: CameraFailure::Busy,
            request: 4
        }
    ));
    // The call goes on, and the camera stays closed though a preview is still bound.
    let quiet = call.reports_within(Duration::from_millis(300)).await;
    assert!(
        !quiet.iter().any(|kind| matches!(
            kind,
            MediaReportKind::CameraCapture(_) | MediaReportKind::Fatal(_)
        )),
        "{quiet:?}"
    );
    assert_eq!(cameras.opened(), 1);

    // A new request opens it again.
    call.send(MediaCommand::SetCamera {
        on: true,
        request: 5,
    });
    assert_eq!(call.camera_state().await, CaptureState::Active);
    assert!(
        next_frame(&destination)
            .await
            .with_planes(synthetic_frame_number)
            .unwrap()
            .is_some()
    );
    assert_eq!(cameras.opened(), 2);
    call.drain().await;
}

#[tokio::test]
async fn a_missing_camera_is_unavailable_and_tried_again_only_on_request() {
    let cameras = Arc::new(Cameras {
        missing: AtomicBool::new(true),
        ..Cameras::default()
    });
    let mut call = Call::start(&cameras).await;

    call.send(MediaCommand::SetCamera {
        on: true,
        request: 1,
    });
    assert_eq!(call.camera_state().await, CaptureState::Unavailable);
    let failed = call
        .next(|kind| matches!(kind, MediaReportKind::CameraFailed { .. }))
        .await;
    assert!(matches!(
        failed,
        MediaReportKind::CameraFailed {
            failure: CameraFailure::Unavailable,
            request: 1
        }
    ));
    // Other commands don't retry it.
    call.send(MediaCommand::SetMuted { muted: true });
    call.reports_within(Duration::from_millis(200)).await;
    assert_eq!(cameras.opened(), 1);

    // A preview is a new request: tried, and it fails the same way.
    call.send(show(&preview(1)));
    call.next(|kind| matches!(kind, MediaReportKind::CameraFailed { .. }))
        .await;
    assert_eq!(cameras.opened(), 2);
    call.drain().await;
}

#[tokio::test]
async fn the_end_of_the_call_revokes_the_preview_and_closes_the_camera() {
    let cameras = Arc::new(Cameras::default());
    let call = Call::start(&cameras).await;
    let destination = preview(1);
    call.send(show(&destination));
    let held = next_frame(&destination).await;

    call.drain().await;

    assert!(!held.is_current());
    drop(held);
    assert!(destination.take().is_none());
    let latest = cameras
        .latest
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .expect("a camera was opened");
    assert_eq!(latest.current_state(), gst::State::Null);
    assert!(latest.parent().is_none());
}

/// Run with `--ignored --nocapture`: process threads and file descriptors over 100 rounds of
/// turning the camera and its preview on and off within one call.
#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "resource measurement, run on demand"]
async fn camera_toggles_plateau() {
    fn resources() -> (usize, usize) {
        let count = |path| std::fs::read_dir(path).map_or(0, Iterator::count);
        (count("/proc/self/task"), count("/proc/self/fd"))
    }
    let cameras = Arc::new(Cameras::default());
    let mut call = Call::start(&cameras).await;
    let mut samples = Vec::new();
    for round in 0..110u64 {
        let destination = preview(round + 1);
        call.send(MediaCommand::SetCamera {
            on: true,
            request: round * 2 + 1,
        });
        call.send(show(&destination));
        assert_eq!(call.camera_state().await, CaptureState::Active);
        next_frame(&destination).await;
        call.send(MediaCommand::SetLocalPreview { destination: None });
        call.send(MediaCommand::SetCamera {
            on: false,
            request: round * 2 + 2,
        });
        assert_eq!(call.camera_state().await, CaptureState::Inactive);
        if round >= 10 {
            samples.push(resources());
        }
    }
    call.drain().await;
    let (first, last) = (samples[0], samples[samples.len() - 1]);
    let peak = samples.iter().fold((0, 0), |peak, sample| {
        (peak.0.max(sample.0), peak.1.max(sample.1))
    });
    println!(
        "100 camera and preview toggles: threads {} → {} (peak {}), FDs {} → {} (peak {}), camera opened {} times",
        first.0,
        last.0,
        peak.0,
        first.1,
        last.1,
        peak.1,
        cameras.opened()
    );
    assert!(last.0 <= first.0 + 2 && last.1 <= first.1 + 2);
    assert!(peak.0 <= first.0 + 6 && peak.1 <= first.1 + 6);
}

#[tokio::test]
async fn a_test_camera_lets_the_camera_go_before_the_call_opens_it() {
    let cameras = Arc::new(Cameras::default());
    let factory = factory(&cameras);
    let tested = preview(7);
    let (tell, told) = std::sync::mpsc::channel();
    let test = factory.device_tests().test_camera(
        Arc::clone(&tested) as Arc<dyn papo_sdk::VideoDestination>,
        move |end| {
            let _ = tell.send(end);
        },
    );
    next_frame(&tested).await;
    assert_eq!(cameras.opened(), 1);

    // A call that only negotiates leaves the test alone.
    let mut call = Call::start_from(&factory).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(told.try_recv().is_err());

    call.send(MediaCommand::SetCamera {
        on: true,
        request: 1,
    });
    assert_eq!(call.camera_state().await, CaptureState::Active);
    assert_eq!(
        told.recv_timeout(Duration::from_secs(1)),
        Ok(papo_call::CameraTestEnd::CallTookIt),
        "the test ended before the call opened the camera"
    );
    assert_eq!(cameras.opened(), 2);
    assert!(tested.is_revoked());
    drop(test);
    call.drain().await;
}

#[tokio::test]
async fn another_camera_chosen_reopens_an_open_camera_and_nothing_else_does() {
    let cameras = Arc::new(Cameras::default());
    let mut call = Call::start(&cameras).await;
    let destination = preview(1);
    call.send(show(&destination));
    assert_eq!(call.camera_state().await, CaptureState::Active);
    next_frame(&destination).await;

    // A device change that isn't the camera's leaves it open.
    call.send(MediaCommand::DevicesChanged);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(cameras.opened(), 1);

    cameras
        .selection
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    call.send(MediaCommand::DevicesChanged);
    tokio::time::timeout(Duration::from_secs(5), async {
        while cameras.opened() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("reopened within 5 s");
    let _ = destination.take();
    next_frame(&destination).await;
    assert_eq!(cameras.opened(), 2);
    call.drain().await;
}
