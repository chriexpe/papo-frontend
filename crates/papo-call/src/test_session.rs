//! The device test session of Settings › Voice and video: Test microphone's level meter
//! (`microphone_test.rs`) and Play a test sound (`test_sound.rs`), on the devices the media
//! factory uses. This module owns the handle a client keeps, and what a running call and the
//! tests share: the call's microphone line, whose sent level the meter shows while the call's
//! microphone is open, rather than open the device a second time; and whether a test holds the
//! device itself, which the call lets go first before it opens the microphone (some devices
//! can't be open twice). One call is offered at a time, the newest: a call whose start fails
//! while an older one still runs leaves the older one unoffered (the SDK starts a call only
//! once the previous one drained).

use crate::{
    LocalPlayback, MediaDevices,
    microphone_test::{MicrophoneTest, MicrophoneTestSettings},
    test_sound::{TestSound, TestSoundUnavailable},
};
use gstreamer as gst;
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicBool, Ordering},
};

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

/// The running call's microphone line, as the engine offers it to tests.
#[derive(Clone, Default)]
pub(crate) struct CallLines {
    hub: Arc<Mutex<Option<CallLine>>>,
    /// How many tests hold a microphone themselves.
    own_captures: Arc<std::sync::atomic::AtomicUsize>,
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
    /// Offers a call's line, its sent level leaving `level_out`, until the registration is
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
        }
    }

    /// The call's line, while a call's microphone is open.
    pub fn open_line(&self) -> Option<OpenLine> {
        let line = self.lock().clone()?;
        line.capture_open
            .load(Ordering::Acquire)
            .then_some(OpenLine {
                id: line.id,
                level_out: line.level_out,
            })
    }

    /// Counts a test's own capture of the microphone until the guard is dropped.
    pub fn own_capture(&self) -> OwnCaptureHeld {
        self.own_captures.fetch_add(1, Ordering::AcqRel);
        OwnCaptureHeld {
            own_captures: Arc::clone(&self.own_captures),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<CallLine>> {
        self.hub.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A call's line offered to tests; dropping it withdraws the line if it is still the one offered.
pub(crate) struct CallLineRegistration {
    lines: CallLines,
    id: u64,
    capture_open: Arc<AtomicBool>,
}

impl CallLineRegistration {
    /// Whether the call's microphone is open now (or about to open).
    pub fn capture(&self, open: bool) {
        self.capture_open.store(open, Ordering::Release);
    }

    /// Whether a test still holds a microphone itself.
    pub fn test_holds_microphone(&self) -> bool {
        self.lines.own_captures.load(Ordering::Acquire) > 0
    }
}

/// A test's own capture of the microphone, counted while this lives.
pub(crate) struct OwnCaptureHeld {
    own_captures: Arc<std::sync::atomic::AtomicUsize>,
}

impl Drop for OwnCaptureHeld {
    fn drop(&mut self) {
        self.own_captures.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Drop for CallLineRegistration {
    fn drop(&mut self) {
        let mut line = self.lines.lock();
        if line.as_ref().is_some_and(|line| line.id == self.id) {
            *line = None;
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
        let first = lines.open(pad());
        assert!(lines.open_line().is_none(), "muted: the test opens its own");
        first.capture(true);
        let open = lines.open_line().unwrap();
        // The next call replaces it; the old one's end changes nothing.
        let second = lines.open(pad());
        second.capture(true);
        assert_ne!(lines.open_line().unwrap().id, open.id);
        drop(first);
        assert!(lines.open_line().is_some());
        drop(second);
        assert!(lines.open_line().is_none());
    }
}
