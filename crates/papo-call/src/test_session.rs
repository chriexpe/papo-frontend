//! The device test session of Settings › Voice and video: Test microphone's level meter
//! (`microphone_test.rs`), Play a test sound (`test_sound.rs`) and Test camera (`camera_test.rs`),
//! on the devices the media factory uses. This module owns the handle a client keeps, and what a
//! running call and the tests share: the call's microphone line, whose sent level the meter shows
//! while the call's microphone is open, rather than open the device a second time; and whether a
//! test holds the device itself, which the call lets go first before it opens the microphone (some
//! devices can't be open twice), and likewise a Test camera's capture, which lets go for a call
//! that opens its camera. One call is offered at a time, the newest: a call whose start fails while
//! an older one still runs leaves the older one unoffered (the SDK starts a call only once the
//! previous one drained).

use crate::{
    LocalPlayback, MediaDevices,
    camera_test::{CameraTest, CameraTestEnd},
    microphone_test::{MicrophoneTest, MicrophoneTestSettings},
    test_sound::{TestSound, TestSoundUnavailable},
};
use gstreamer as gst;
use papo_sdk::VideoDestination;
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Tests of the microphone and the speaker, outside calls and during them. Cheap to clone; made
/// by [`crate::GstreamerMediaFactory::device_tests`].
#[derive(Clone)]
pub struct DeviceTests {
    pub(crate) devices: Arc<dyn MediaDevices>,
    pub(crate) local_playback: LocalPlayback,
    pub(crate) calls: CallLines,
}

impl DeviceTests {
    pub(crate) fn new(
        devices: Arc<dyn MediaDevices>,
        local_playback: LocalPlayback,
        calls: CallLines,
    ) -> Self {
        Self {
            devices,
            local_playback,
            calls,
        }
    }

    /// Starts Test microphone: `level_dbov` hears the level of what the microphone sends, in
    /// dBov (none while nothing is measured), every 50 ms on the test's own thread, until the
    /// test is dropped. See [`MicrophoneTest`].
    #[must_use]
    pub fn test_microphone(
        &self,
        settings: MicrophoneTestSettings,
        level_dbov: impl Fn(Option<i8>) + Send + 'static,
    ) -> MicrophoneTest {
        MicrophoneTest::start(self.clone(), settings, Box::new(level_dbov))
    }

    /// Starts Test camera outside a call: the chosen camera shown in `destination` until the
    /// test is dropped, which revokes it. `ended` is called on the test's thread if the test
    /// ends by itself: the camera couldn't open or stopped, or a call opened its camera. During
    /// a call, show the call's own preview instead (the SDK's `bind_local_preview`): one
    /// capture. See [`CameraTest`].
    #[must_use]
    pub fn test_camera(
        &self,
        destination: Arc<dyn VideoDestination>,
        ended: impl FnOnce(CameraTestEnd) + Send + 'static,
    ) -> CameraTest {
        CameraTest::start(self.clone(), destination, Box::new(ended))
    }

    /// Plays the test sound once at `output_volume_percent` (0–200): through the open call
    /// that takes Papo's sound, else on the chosen speaker. Returns at once: the sound starts on
    /// a thread of its own. `finished` is called on that thread when the sound ends by itself
    /// (played out, refused by the call, no speaker, or failed), never when it is dropped. See
    /// [`TestSound`].
    ///
    /// # Errors
    /// This GStreamer can't decode it (an element missing).
    pub fn play_test_sound(
        &self,
        output_volume_percent: u16,
        finished: impl FnOnce() + Send + 'static,
    ) -> Result<TestSound, TestSoundUnavailable> {
        TestSound::play(self, output_volume_percent, Box::new(finished))
    }
}

/// The running call's microphone line, as the engine offers it to tests, and the camera both
/// may want.
#[derive(Clone)]
pub(crate) struct CallLines {
    hub: Arc<Mutex<Option<CallLine>>>,
    /// The native device belongs to exactly one graph, from admission through release.
    microphone: Arc<Semaphore>,
    /// How many tests hold a camera themselves.
    own_cameras: Arc<std::sync::atomic::AtomicUsize>,
    /// A call is about to open its camera, or has it open: a test's own capture lets go.
    call_wants_camera: Arc<AtomicBool>,
}

impl Default for CallLines {
    fn default() -> Self {
        Self {
            hub: Arc::default(),
            microphone: Arc::new(Semaphore::new(1)),
            own_cameras: Arc::default(),
            call_wants_camera: Arc::default(),
        }
    }
}

#[derive(Clone)]
struct CallLine {
    /// By registration, so a test can tell one call from the next.
    id: u64,
    level_out: gst::Pad,
    capture_open: Arc<AtomicBool>,
}

/// The line a test should read: the call's, while its microphone is open.
pub(crate) struct OpenLine {
    pub id: u64,
    pub level_out: gst::Pad,
}

impl CallLines {
    /// Offers a call's line, the microphone's level as it would be sent (ahead of the
    /// transmission gate) leaving `level_out`, until the registration is
    /// dropped. The newest call is the one offered.
    pub fn open(&self, level_out: gst::Pad) -> CallLineRegistration {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let capture_open = Arc::new(AtomicBool::new(false));
        *self.lock() = Some(CallLine {
            id,
            level_out,
            capture_open: Arc::clone(&capture_open),
        });
        CallLineRegistration {
            lines: self.clone(),
            id,
            capture_open,
            microphone: None,
        }
    }

    /// The call's line, while a call's microphone is open.
    pub fn open_line(&self) -> Option<OpenLine> {
        let line = self.lock().clone()?;
        line.capture_open
            .load(Ordering::SeqCst)
            .then_some(OpenLine {
                id: line.id,
                level_out: line.level_out,
            })
    }

    /// A meter or recorder may own the device only while a call has no competing request.
    pub fn claim_microphone(&self) -> Option<OwnedSemaphorePermit> {
        let permit = self.microphone.clone().try_acquire_owned().ok()?;
        self.open_line().is_none().then_some(permit)
    }

    /// Counts a test's own camera capture until the guard is dropped.
    pub fn own_camera(&self) -> CameraCaptureHeld {
        // SeqCst with `call_wants_camera` and the call's side: a test that counts itself first
        // and then looks, against a call that says it wants the camera and then looks, never
        // both miss each other.
        self.own_cameras.fetch_add(1, Ordering::SeqCst);
        CameraCaptureHeld {
            own_cameras: Arc::clone(&self.own_cameras),
        }
    }

    /// Whether a call wants the camera now: a test's own capture of it lets go.
    pub fn call_wants_camera(&self) -> bool {
        self.call_wants_camera.load(Ordering::SeqCst)
    }

    fn lock(&self) -> MutexGuard<'_, Option<CallLine>> {
        self.hub.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A call's line offered to tests; dropping it withdraws the line if it is still the one offered.
pub(crate) struct CallLineRegistration {
    microphone: Option<OwnedSemaphorePermit>,
    lines: CallLines,
    id: u64,
    capture_open: Arc<AtomicBool>,
}

impl CallLineRegistration {
    /// Signals incumbent capture owners to yield, taking the permit immediately if available.
    pub fn request_microphone(&mut self) -> bool {
        self.capture_open.store(true, Ordering::Release);
        if self.microphone.is_none() {
            self.microphone = self.lines.microphone.clone().try_acquire_owned().ok();
        }
        self.microphone.is_some()
    }

    /// The engine selects on this alongside mute, shutdown and signalling. The observed
    /// release of the incumbent's real native graph makes the permit available.
    pub fn pending_microphone(&self) -> Option<Arc<Semaphore>> {
        (self.microphone.is_none() && self.capture_open.load(Ordering::Acquire))
            .then(|| self.lines.microphone.clone())
    }

    pub fn accept_microphone(&mut self, permit: OwnedSemaphorePermit) {
        self.microphone = Some(permit);
    }

    /// Called only after the graph operation finishes. An unfulfilled unmute keeps its
    /// reservation pending, whereas a mute or failed open relinquishes it.
    pub fn capture_state(&mut self, open: bool, muted: bool) {
        if !open && (muted || self.microphone.is_some()) {
            self.capture_open.store(false, Ordering::Release);
            self.microphone = None;
        }
    }

    /// Whether this call wants its camera (about to open it, or has it open).
    pub fn camera_wanted(&self, wanted: bool) {
        self.lines
            .call_wants_camera
            .store(wanted, Ordering::Release);
    }

    /// Whether a test still holds a camera itself.
    pub fn test_holds_camera(&self) -> bool {
        self.lines.own_cameras.load(Ordering::Acquire) > 0
    }
}

/// A Settings camera capture, counted while this lives.
pub(crate) struct CameraCaptureHeld {
    own_cameras: Arc<std::sync::atomic::AtomicUsize>,
}

impl Drop for CameraCaptureHeld {
    fn drop(&mut self) {
        self.own_cameras.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Drop for CallLineRegistration {
    fn drop(&mut self) {
        let mut line = self.lines.lock();
        if line.as_ref().is_some_and(|line| line.id == self.id) {
            *line = None;
            // An ended call no longer wants the camera; a newer call says so itself.
            self.lines.call_wants_camera.store(false, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad() -> gst::Pad {
        gst::init().unwrap();
        gst::Pad::builder(gst::PadDirection::Src).build()
    }

    #[test]
    fn a_call_s_line_is_offered_only_while_its_microphone_is_open() {
        let lines = CallLines::default();
        assert!(lines.open_line().is_none());
        let mut first = lines.open(pad());
        assert!(lines.open_line().is_none(), "muted: the test opens its own");
        assert!(first.request_microphone());
        let open = lines.open_line().unwrap();
        // The next call replaces it; the old one's end changes nothing.
        let mut second = lines.open(pad());
        assert!(!second.request_microphone());
        assert_ne!(lines.open_line().unwrap().id, open.id);
        drop(first);
        assert!(lines.open_line().is_some());
        drop(second);
        assert!(lines.open_line().is_none());
    }
}
