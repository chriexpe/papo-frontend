//! Test camera outside a call (`docs/design.md` §17.9): the chosen camera shown to the person in
//! the settings' preview, on a thread of the test's own. The camera opens only while a test runs
//! and closes when it is dropped; it never starts on its own.
//!
//! The capture is the call's own unit (`camera_capture.rs`), in a graph of the test's own, with
//! only its preview arm: what the preview shows is what a call would capture. During a call the
//! host shows the call's own preview instead (one capture for both); this test is for when no
//! call has the camera. When a call is about to open its camera, the test's capture lets go
//! first (the engine waits for it, `TEST_YIELD`), since a camera open twice reads as busy, and
//! the test ends.
//!
//! The test binds its destination: ending it, however it ends, revokes the destination, so the
//! presenter takes the picture down.

use crate::{
    camera_capture::{CameraCapture, failure_of},
    test_session::DeviceTests,
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{CameraFacing, CameraFailure, VideoDestination};
use std::{
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError},
    },
    time::Duration,
};

/// How often the test looks at its graph and at whether a call wants the camera.
const WATCH_PERIOD: Duration = Duration::from_millis(50);
/// The raw format the test captures in: what the preview takes, so it passes through.
const PREVIEW_FORMAT: &str = "NV12";

/// Why a Test camera ended by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CameraTestEnd {
    /// The camera couldn't open, or stopped.
    Failed(CameraFailure),
    /// A call opened its camera: the test let it go.
    CallTookIt,
}

/// A running Test camera. Dropping it stops the test, lets the camera go and revokes the
/// destination, on the test's thread: dropping never waits.
pub struct CameraTest {
    _stop: mpsc::Sender<()>,
}

impl CameraTest {
    pub(crate) fn start(
        session: DeviceTests,
        destination: Arc<dyn VideoDestination>,
        ended: Box<dyn FnOnce(CameraTestEnd) + Send>,
    ) -> Self {
        let (stop, stopped) = mpsc::channel();
        // Shared with the thread, so a thread that never starts still ends the test.
        let finish = Arc::new(std::sync::Mutex::new(Some((destination, ended))));
        let on_thread = Arc::clone(&finish);
        let spawned = std::thread::Builder::new()
            .name("papo-camera-test".into())
            .spawn(move || {
                let Some((destination, ended)) = take(&on_thread) else {
                    return;
                };
                let end = run(&session, &destination, &stopped);
                destination.revoke();
                if let Some(end) = end {
                    ended(end);
                }
            });
        if spawned.is_err() {
            log::warn!("Test camera couldn't start its thread");
            if let Some((destination, ended)) = take(&finish) {
                destination.revoke();
                ended(CameraTestEnd::Failed(CameraFailure::Unavailable));
            }
        }
        Self { _stop: stop }
    }
}

/// What a test hands its thread: its destination and what to tell when it ends by itself.
type Finish = (
    Arc<dyn VideoDestination>,
    Box<dyn FnOnce(CameraTestEnd) + Send>,
);

/// Takes what the test hands over, once.
fn take(finish: &std::sync::Mutex<Option<Finish>>) -> Option<Finish> {
    finish
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
}

/// Runs the test until it is dropped (`None`) or ends by itself.
fn run(
    session: &DeviceTests,
    destination: &Arc<dyn VideoDestination>,
    stopped: &mpsc::Receiver<()>,
) -> Option<CameraTestEnd> {
    // Counted before looking whether a call wants the camera, and until after it closed: a call
    // that wants it either sees the count and waits, or is seen here.
    let _held = session.calls.own_camera();
    if session.calls.call_wants_camera() {
        return Some(CameraTestEnd::CallTookIt);
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return Some(CameraTestEnd::Failed(CameraFailure::Unavailable)),
    };
    let mut open = match OpenTest::open(session, destination, &runtime) {
        Ok(open) => open,
        Err(failure) => return Some(CameraTestEnd::Failed(failure)),
    };
    let end = loop {
        match stopped.recv_timeout(WATCH_PERIOD) {
            Err(RecvTimeoutError::Timeout) => {}
            // Dropped (the sender never sends).
            Ok(()) | Err(RecvTimeoutError::Disconnected) => break None,
        }
        if let Some(failure) = open.failure() {
            break Some(CameraTestEnd::Failed(failure));
        }
        if session.calls.call_wants_camera() {
            break Some(CameraTestEnd::CallTookIt);
        }
    };
    runtime.block_on(open.close());
    end
}

/// The test's graph with the camera open in it.
struct OpenTest {
    graph: gst::Pipeline,
    capture: Option<CameraCapture>,
}

impl OpenTest {
    fn open(
        session: &DeviceTests,
        destination: &Arc<dyn VideoDestination>,
        runtime: &tokio::runtime::Runtime,
    ) -> Result<Self, CameraFailure> {
        crate::init_gstreamer().map_err(|_| CameraFailure::Unavailable)?;
        let source = session
            .devices
            .camera(CameraFacing::Front)
            .ok_or(CameraFailure::Unavailable)?;
        let graph = gst::Pipeline::new();
        graph
            .set_state(gst::State::Playing)
            .map_err(|_| CameraFailure::Unavailable)?;
        let mut test = OpenTest {
            graph,
            capture: None,
        };
        let capture =
            test.capture
                .insert(CameraCapture::open(&test.graph, source, PREVIEW_FORMAT)?);
        runtime
            .block_on(capture.preview_to(&test.graph, Arc::clone(destination)))
            .map_err(|_| CameraFailure::Unavailable)?;
        Ok(test)
    }

    /// Why the camera stopped, if it did. Reads every message waiting, so none piles up over a
    /// long test.
    fn failure(&self) -> Option<CameraFailure> {
        let bus = self.graph.bus()?;
        let mut failure = None;
        while let Some(message) = bus.pop() {
            if let gst::MessageView::Error(error) = message.view() {
                failure = Some(failure_of(&error.error()));
            }
        }
        failure
    }

    async fn close(&mut self) {
        if let Some(mut capture) = self.capture.take() {
            capture.stop_preview().await;
        }
    }
}

impl Drop for OpenTest {
    fn drop(&mut self) {
        self.capture = None;
        let _ = self.graph.set_state(gst::State::Null);
    }
}

#[cfg(test)]
#[path = "camera_test_tests.rs"]
mod tests;
