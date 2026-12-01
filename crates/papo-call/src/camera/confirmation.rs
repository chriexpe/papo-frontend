//! Whether the server receives the camera's publication: it announces a camera (`camera_on`)
//! only once its packets reached it, and withdraws the announcement when an offer stops the
//! camera. The SDK tells the engine each change (`MediaCommand::CameraAnnounced`).
//!
//! A publication counts as received once announced. Until then the network can't suspend it
//! (`congestion.rs`): its packets are what makes the server announce it. And it can't stay
//! unannounced for good: [`CONFIRM_TIMEOUT`] after the answer to the offer that published it,
//! still unannounced, the camera fails like any camera that can't be sent, so nobody keeps a
//! camera on that nobody receives. The deadline is checked on the engine's statistics tick;
//! it adds no timer.
//!
//! An announcement belongs to one publication: stopping publication forgets it, so the next
//! publication waits for its own. A server that announces the intent (`voice_camera`) rather
//! than the packets, as the test fixtures do, confirms early; that only lets the network
//! suspend sooner.

use super::Camera;
use std::time::{Duration, Instant};

/// How long after the answer to its offer a publication may stay unannounced before the camera
/// fails. Announcements on the pinned backend come within about 2 s of the first packets (B2's
/// starts); the starts that were never announced still weren't after 10 s.
pub(crate) const CONFIRM_TIMEOUT: Duration = Duration::from_secs(10);

/// The server's side of the current publication.
#[derive(Default)]
pub(super) struct Confirmation {
    /// The server announces the camera now.
    announced: bool,
    /// When an unannounced publication fails, from the answer to its offer.
    deadline: Option<Instant>,
}

impl Confirmation {
    /// Publication stopped: what the server said was about that one.
    pub(super) fn forget(&mut self) {
        *self = Confirmation::default();
    }
}

impl Camera {
    /// The server announces this peer's camera as `announced`, now.
    pub fn announced(&mut self, announced: bool) {
        self.confirmation.announced = announced;
        if announced {
            self.confirmation.deadline = None;
        }
    }

    /// An answer arrived at `now`. Call it before the camera reconciles for that answer: an
    /// unannounced publication made before this answer was published by the offer it answers,
    /// so its deadline starts here; one made after waits for the next answer.
    pub fn answered(&mut self, now: Instant) {
        if self.published && !self.confirmation.announced && self.confirmation.deadline.is_none() {
            self.confirmation.deadline = Some(now + CONFIRM_TIMEOUT);
        }
    }

    /// The publication is the server's: published, and announced.
    pub(super) fn confirmed(&self) -> bool {
        self.published && self.confirmation.announced
    }

    /// The server announces the camera (what the person sees as "on" for everyone else).
    pub fn received(&self) -> bool {
        self.confirmation.announced
    }

    /// The publication is still unannounced at `now`, past its deadline.
    pub fn unannounced_at(&self, now: Instant) -> bool {
        self.published
            && !self.confirmation.announced
            && self
                .confirmation
                .deadline
                .is_some_and(|deadline| now >= deadline)
    }
}
