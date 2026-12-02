//! The shell's side of Test camera (`docs/design.md` §17.9): the preview of what others see.
//!
//! The camera opens only while the test runs: pressed, never by itself when the page opens. Its
//! picture comes from one capture: during a call, the call's own preview (bound through the SDK
//! and shared with your tile, `call_videos`); outside one, `papo-call`'s test, with a presenter
//! of its own. Either way it is drawn as others see it, the right way round.
//!
//! It ends on Stop the test, leaving the page, closing the panel, a search typed over the page,
//! the window going off screen, and quitting; when the camera fails (a notice says why, the
//! call's own through a call); and when the call it ran through ends. Another camera chosen
//! starts its own capture again with that one. A test outside a call goes on when a call starts, until
//! the call opens its camera: then `papo-call` ends it and it goes on through the call's own
//! preview, so the camera is never open twice.
//!
//! Owns these transitions; the row is `settings::camera_preview`'s, the access `call_camera`'s.

use std::sync::Arc;

use papo_call::{CameraTestEnd, CpuVideoDestination};
use papo_sdk::{CallWarning, CameraFailure, Uuid, VideoDestinationId, VideoKind, VideoTarget};

use super::Shell;
use super::call_camera::CameraWish;
use crate::call::CallNotice;
use crate::call_layout::tile_aspect;
use crate::call_video::CallVideo;
use crate::call_videos::VideoKey;
use crate::settings::PageId;
use crate::settings::rows::CameraPreview;

/// Test camera, running.
pub(crate) enum CameraTest {
    /// Waiting for the camera's access.
    Asking,
    /// Through the call's own preview; the call is `attempt`.
    InCall(papo_sdk::CallAttemptId),
    /// Outside a call: the test's own capture and presenter.
    Own {
        /// Which test it is: an end from an earlier one is dropped.
        number: u64,
        video: CallVideo,
        /// The test itself; none where no device tests exist (tests, no engine).
        _running: Option<papo_call::CameraTest>,
    },
}

/// Numbers the destinations Test camera makes itself, apart from the call's.
const TEST_DESTINATION_BASE: u64 = 1 << 40;

impl Shell {
    /// Test camera: the camera shows in the preview until the test stops.
    pub(crate) fn start_camera_test(&mut self) {
        if self.voice.camera_test.is_some() {
            return;
        }
        self.voice.camera_test = Some(CameraTest::Asking);
        self.with_camera(CameraWish::Test);
    }

    /// The camera may be opened: the test starts, through the call if there is one.
    pub(super) fn camera_test_may_start(&mut self) {
        if !matches!(self.voice.camera_test, Some(CameraTest::Asking)) {
            // Stopped while access was asked for.
            return;
        }
        if let Some(active) = self.call.active() {
            self.voice.camera_test = Some(CameraTest::InCall(active.attempt));
            self.follow_call_videos();
            return;
        }
        self.voice.camera_tests_started += 1;
        let number = self.voice.camera_tests_started;
        let destination = Arc::new(CpuVideoDestination::new(
            VideoDestinationId::from_raw(TEST_DESTINATION_BASE + number),
            VideoTarget {
                participant: Uuid::nil(),
                kind: VideoKind::Camera,
            },
        ));
        let video = CallVideo::new(Arc::clone(&destination));
        if let Some(waker) = self.calls.videos.waker() {
            video.surface().set_waker(waker);
        }
        let running = match (&self.voice.media, &self.sdk) {
            (Some(media), Some(sdk)) => {
                let updates = sdk.updates();
                Some(media.tests.test_camera(destination, move |end| {
                    updates.send_tx(move |shell, tx| shell.camera_test_ended(number, end, tx));
                }))
            }
            _ => None,
        };
        self.voice.camera_test = Some(CameraTest::Own {
            number,
            video,
            _running: running,
        });
    }

    /// Stop the test, or what it showed on going away: the camera closes (or the call's
    /// preview is let go, unless your tile shows it).
    pub(crate) fn stop_camera_test(&mut self) {
        if self.voice.camera_test.take().is_some() {
            self.follow_call_videos();
        }
    }

    /// Test `number` outside a call ended by itself.
    fn camera_test_ended(&mut self, number: u64, end: CameraTestEnd, tx: &mut rune::Tx) -> bool {
        let current = matches!(
            self.voice.camera_test,
            Some(CameraTest::Own { number: running, .. }) if running == number
        );
        if !current {
            return false;
        }
        self.voice.camera_test = None;
        match end {
            // The call has the camera now: the test goes on through it. A call already ending
            // (none shown) ends the test instead: starting again would only be taken again.
            CameraTestEnd::CallTookIt => {
                if self.call.active().is_some() {
                    self.voice.camera_test = Some(CameraTest::Asking);
                    self.camera_test_may_start();
                }
            }
            CameraTestEnd::Failed(failure) => {
                let busy = failure == CameraFailure::Busy;
                self.call_notice(CallNotice::CameraFailed { busy }, tx);
            }
            _ => {}
        }
        true
    }

    /// The window's poll: Test camera stops once its row no longer shows (the panel closed,
    /// another page, a search typed over it), or once the call it ran through is over. Returns
    /// whether the view changed.
    pub(super) fn poll_camera_test(&mut self) -> bool {
        let Some(test) = &self.voice.camera_test else {
            return false;
        };
        let shown = self
            .settings
            .as_ref()
            .is_some_and(|panel| panel.page() == PageId::Voice && panel.query().is_empty());
        // Through a call: over with the call, or with its camera failing (the call says why).
        let call_over = match test {
            CameraTest::InCall(attempt) => self.call.active().is_none_or(|active| {
                active.attempt != *attempt
                    || active.warnings.iter().any(|warning| {
                        matches!(
                            warning,
                            CallWarning::CameraBusy | CallWarning::CameraUnavailable
                        )
                    })
            }),
            CameraTest::Asking | CameraTest::Own { .. } => false,
        };
        if shown && !call_over {
            return false;
        }
        self.stop_camera_test();
        true
    }

    /// Another camera was chosen: Test camera's own capture starts again with it (one through
    /// the call reopens with the call's).
    pub(super) fn restart_own_camera_test(&mut self) {
        if matches!(self.voice.camera_test, Some(CameraTest::Own { .. })) {
            self.voice.camera_test = Some(CameraTest::Asking);
            self.camera_test_may_start();
        }
    }

    /// Test camera runs through the call's own preview.
    pub(super) fn camera_test_in_call(&self) -> bool {
        matches!(self.voice.camera_test, Some(CameraTest::InCall(_)))
    }

    /// The preview row as the page draws it.
    pub(super) fn camera_preview(&self, name: String) -> CameraPreview {
        let video = match &self.voice.camera_test {
            Some(CameraTest::Own { video, .. }) => Some(video),
            Some(CameraTest::InCall(_)) => self.calls.videos.video(VideoKey::Preview),
            Some(CameraTest::Asking) | None => None,
        };
        let picture = video.and_then(|video| {
            let aspect = video.picture_aspect()?;
            Some((video.surface().clone(), tile_aspect(Some(aspect))))
        });
        CameraPreview {
            testing: self.voice.camera_test.is_some(),
            picture,
            name,
        }
    }

    /// The test's own picture's shape, to tell when it came, went or changed since the page
    /// last drew it; `None` while it has none (or runs through the call, whose presenters the
    /// call's videos watch).
    pub(super) fn camera_test_picture(&self) -> Option<f32> {
        match &self.voice.camera_test {
            Some(CameraTest::Own { video, .. }) => video
                .picture_aspect()
                .map(|aspect| tile_aspect(Some(aspect))),
            _ => None,
        }
    }
}
