//! Test camera on the synthetic camera: it shows frames, lets the camera go when dropped or when
//! a call wants it, and says why it ended by itself.

use super::*;
use crate::{
    CpuVideoDestination, LocalPlayback, MediaDevices, synthetic_camera::synthetic_camera,
    test_session::CallLines,
};
use papo_sdk::{Uuid, VideoDestinationId, VideoKind, VideoTarget};
use std::time::Instant;

struct Synthetic;

impl MediaDevices for Synthetic {
    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        synthetic_camera()
    }
}

struct NoCamera;

impl MediaDevices for NoCamera {
    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        None
    }
}

fn tests(devices: impl MediaDevices) -> (DeviceTests, CallLines) {
    let calls = CallLines::default();
    let session = DeviceTests::new(Arc::new(devices), LocalPlayback::new(), calls.clone());
    (session, calls)
}

fn preview() -> Arc<CpuVideoDestination> {
    Arc::new(CpuVideoDestination::new(
        VideoDestinationId::from_raw(3),
        VideoTarget {
            participant: Uuid::nil(),
            kind: VideoKind::Camera,
        },
    ))
}

/// Waits up to 5 s for `done`.
fn eventually(mut done: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn ended() -> (
    impl FnOnce(CameraTestEnd) + Send + 'static,
    mpsc::Receiver<CameraTestEnd>,
) {
    let (tell, told) = mpsc::channel();
    (
        move |end| {
            let _ = tell.send(end);
        },
        told,
    )
}

#[test]
fn the_test_shows_the_camera_and_dropping_it_lets_the_camera_go() {
    crate::init_gstreamer().unwrap();
    let (session, calls) = tests(Synthetic);
    let shown = preview();
    let (on_end, told) = ended();
    let test = session.test_camera(Arc::clone(&shown) as Arc<dyn VideoDestination>, on_end);

    assert!(eventually(|| shown.take().is_some()), "a frame within 5 s");
    let registration = calls.open(gst::Pad::builder(gst::PadDirection::Src).build());
    assert!(registration.test_holds_camera());

    drop(test);
    assert!(eventually(|| !registration.test_holds_camera()));
    assert!(shown.is_revoked(), "the presenter takes the picture down");
    assert!(told.try_recv().is_err(), "dropping isn't an end of its own");
}

#[test]
fn a_call_that_wants_the_camera_ends_the_test() {
    crate::init_gstreamer().unwrap();
    let (session, calls) = tests(Synthetic);
    let shown = preview();
    let (on_end, told) = ended();
    let _test = session.test_camera(Arc::clone(&shown) as Arc<dyn VideoDestination>, on_end);
    assert!(eventually(|| shown.take().is_some()), "a frame within 5 s");

    let registration = calls.open(gst::Pad::builder(gst::PadDirection::Src).build());
    registration.camera_wanted(true);

    assert_eq!(
        told.recv_timeout(Duration::from_secs(5)),
        Ok(CameraTestEnd::CallTookIt)
    );
    assert!(eventually(|| !registration.test_holds_camera()));
    assert!(shown.is_revoked());
}

#[test]
fn without_a_camera_the_test_ends_unavailable() {
    crate::init_gstreamer().unwrap();
    let (session, _calls) = tests(NoCamera);
    let shown = preview();
    let (on_end, told) = ended();
    let _test = session.test_camera(Arc::clone(&shown) as Arc<dyn VideoDestination>, on_end);
    assert_eq!(
        told.recv_timeout(Duration::from_secs(5)),
        Ok(CameraTestEnd::Failed(CameraFailure::Unavailable))
    );
    assert!(shown.is_revoked());
}
