//! Whether the server receives a publication: it announces a camera (`camera_on`) or a shared
//! screen (`screen_sharing`) only once its packets reached it, and withdraws the announcement
//! when an offer stops it. The SDK tells the engine each change (`MediaCommand::CameraAnnounced`,
//! `MediaCommand::ScreenAnnounced`).
//!
//! A publication counts as received once announced. Until then the network can't suspend it
//! (`congestion.rs`): its packets are what makes the server announce it. And it can't stay
//! unannounced for good: [`CONFIRM_TIMEOUT`] of connected transport after the answer to the offer
//! that published it (or after the server withdrew an announcement it hadn't been asked to),
//! still unannounced, it fails like any publication that can't be sent, so nobody keeps a
//! camera on, or a screen shared, that nobody receives. The time counts only while the transport
//! is connected, and starts over when it connects again: a slow or dropped connection is the
//! transport's to say, not the publication's. The deadline is checked on the engine's statistics
//! tick; it adds no timer.
//!
//! An announcement belongs to one publication: stopping publication forgets it, so the next
//! publication waits for its own. A server that announces the intent (`voice_camera`) rather
//! than the packets, as the test fixtures do, confirms early; that only lets the network
//! suspend sooner.

use super::Publication;
use std::time::{Duration, Instant};

/// How long after the answer to its offer a publication may stay unannounced before it fails.
/// Announcements on the pinned backend come within about 2 s of the first packets (B2's starts);
/// the starts that were never announced still weren't after 10 s.
pub(crate) const CONFIRM_TIMEOUT: Duration = Duration::from_secs(10);

/// The server's side of the current publication.
#[derive(Default)]
pub(super) struct Confirmation {
    /// The server announces the publication now.
    announced: bool,
    /// A publication waits for its announcement (its offer was answered, or the server withdrew
    /// it unasked).
    awaited: bool,
    /// The transport is connected: the deadline runs.
    connected: bool,
    /// When an unannounced publication fails; `None` while nothing is awaited or the transport
    /// isn't connected.
    deadline: Option<Instant>,
}

impl Confirmation {
    /// Publication stopped: what the server said was about that one.
    pub(super) fn forget(&mut self) {
        *self = Confirmation {
            connected: self.connected,
            ..Confirmation::default()
        };
    }

    /// The publication stopped being wanted while still published (it failed with an answer
    /// awaited): what the server said holds, but nothing waits for an announcement any more, so
    /// the failure isn't reported again and a re-enable gets a deadline of its own.
    pub(super) fn stop_waiting(&mut self) {
        self.awaited = false;
        self.deadline = None;
    }

    /// Waits for the announcement from `now`, while connected, unless already waiting.
    fn await_from(&mut self, now: Instant) {
        self.awaited = true;
        if self.connected && self.deadline.is_none() {
            self.deadline = Some(now + CONFIRM_TIMEOUT);
        }
    }
}

impl Publication {
    /// The server announces this publication as `announced`, at `now`. A withdrawal of a
    /// publication still sent (none was asked for) waits for the next announcement, with a
    /// deadline.
    pub fn announced(&mut self, announced: bool, now: Instant) {
        self.confirmation.announced = announced;
        if announced {
            self.confirmation.awaited = false;
            self.confirmation.deadline = None;
        } else if self.published {
            self.confirmation.await_from(now);
        }
    }

    /// An answer arrived at `now`. Call it before the publication reconciles for that answer: an
    /// unannounced publication made before this answer was published by the offer it answers,
    /// so it waits from here; one made after waits for the next answer.
    pub fn answered(&mut self, now: Instant) {
        if let Some(line) = self.line.as_ref() {
            line.answered();
        }
        if self.published && !self.confirmation.announced {
            self.confirmation.await_from(now);
        }
    }

    /// The transport connected (`true`) or dropped, at `now`: an awaited announcement's
    /// deadline runs only while connected, from the moment it connects.
    pub fn transport_connected(&mut self, connected: bool, now: Instant) {
        self.confirmation.connected = connected;
        if !connected {
            self.confirmation.deadline = None;
        } else if self.confirmation.awaited && !self.confirmation.announced {
            self.confirmation.await_from(now);
        }
    }

    /// The publication is the server's: published, and announced.
    pub fn confirmed(&self) -> bool {
        self.published && self.confirmation.announced
    }

    /// The server announces it (what the person sees as "on" for everyone else).
    pub fn received(&self) -> bool {
        self.confirmation.announced
    }

    /// The publication is still `wanted` and unannounced at `now`, past its deadline. A failed
    /// publication isn't wanted: it can't fail again.
    pub fn unannounced_at(&self, wanted: bool, now: Instant) -> bool {
        wanted
            && self.published
            && !self.confirmation.announced
            && self
                .confirmation
                .deadline
                .is_some_and(|deadline| now >= deadline)
    }
}
