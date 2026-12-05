//! Holding push to talk, for one call attempt: which inputs hold it, and the release delay
//! after the last one lets go. Pure: no clock, timer or lock; the attempt feeds it the moment
//! and schedules the delay's end (`mic_gate.rs`).
//!
//! Each input that can hold push to talk (a key while the window has the focus, a desktop's
//! global shortcut registration) is a [`PushToTalkSource`] of the client's choosing. Holds are
//! level-based, per source: a repeated press, a duplicate release or a release from a source
//! that holds nothing changes nothing, and one source letting go never releases another. The
//! client gives a new source to a new key or registration, so neither inherits a hold.
//!
//! A release starts the delay only when it is the last hold; pressing again within it keeps
//! sending without a gap. A cancel (the source was lost: focus, registration, key changed)
//! never waits for the delay. Every change that closes or reopens bumps the epoch, so a delay
//! scheduled before it ends nothing.

use std::collections::BTreeSet;
use std::time::Duration;
use tokio::time::Instant;

/// An input that can hold push to talk, numbered by the client. A new key binding or a new
/// global shortcut registration takes a new number, so it never inherits an earlier hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PushToTalkSource(u64);

impl PushToTalkSource {
    /// The client's number for this input.
    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// The client's number, for diagnostics.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// The release delay running after the last hold let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Releasing {
    /// When it ends.
    until: Instant,
    /// Who let go last: losing that source ends the delay at once.
    source: PushToTalkSource,
}

/// When a release delay ends, and the epoch that fences it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReleaseDue {
    pub(crate) at: Instant,
    pub(crate) epoch: u64,
}

/// Push to talk for one attempt. A new attempt starts with a new one: nothing held.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PushToTalk {
    held: BTreeSet<PushToTalkSource>,
    releasing: Option<Releasing>,
    /// Bumped by every change that ends or replaces a release delay.
    epoch: u64,
}

impl PushToTalk {
    /// Whether the microphone may be sent: something holds it, or its release delay runs.
    pub(crate) fn open(&self) -> bool {
        !self.held.is_empty() || self.releasing.is_some()
    }

    /// `source` went down (again, for a key repeat). A press within the release delay keeps
    /// sending and ends the delay.
    pub(crate) fn press(&mut self, source: PushToTalkSource) {
        if self.releasing.take().is_some() {
            self.epoch += 1;
        }
        self.held.insert(source);
    }

    /// `source` let go at `now`. The last hold to let go starts a `delay` the caller schedules
    /// (returned); with no delay it closes at once. A source that holds nothing changes nothing.
    pub(crate) fn release(
        &mut self,
        source: PushToTalkSource,
        now: Instant,
        delay: Duration,
    ) -> Option<ReleaseDue> {
        if !self.held.remove(&source) || !self.held.is_empty() {
            return None;
        }
        self.epoch += 1;
        if delay.is_zero() {
            return None;
        }
        let until = now + delay;
        self.releasing = Some(Releasing { until, source });
        Some(ReleaseDue {
            at: until,
            epoch: self.epoch,
        })
    }

    /// `source` can no longer say when it lets go: its hold, and a release delay it started,
    /// end now.
    pub(crate) fn cancel(&mut self, source: PushToTalkSource) {
        let held = self.held.remove(&source);
        let started_delay = self
            .releasing
            .is_some_and(|releasing| releasing.source == source);
        if started_delay {
            self.releasing = None;
        }
        if held || started_delay {
            self.epoch += 1;
        }
    }

    /// Every hold and any release delay end now (the microphone turned off, a mode change, the
    /// device replaced).
    pub(crate) fn cancel_all(&mut self) {
        if self.open() {
            self.held.clear();
            self.releasing = None;
            self.epoch += 1;
        }
    }

    /// The delay scheduled with `epoch` ended. Returns whether it closed anything: a delay
    /// already replaced, ended or cancelled is past.
    pub(crate) fn release_due(&mut self, epoch: u64) -> bool {
        if epoch != self.epoch || self.releasing.is_none() {
            return false;
        }
        self.releasing = None;
        self.epoch += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: PushToTalkSource = PushToTalkSource::from_raw(1);
    const GLOBAL: PushToTalkSource = PushToTalkSource::from_raw(2);
    const DELAY: Duration = Duration::from_millis(200);

    /// The paused clock's present: the tests never wait on it.
    fn start() -> Instant {
        Instant::now()
    }

    #[tokio::test(start_paused = true)]
    async fn a_press_opens_and_a_release_closes_after_the_delay() {
        let now = start();
        let mut ptt = PushToTalk::default();
        assert!(!ptt.open());
        ptt.press(KEY);
        assert!(ptt.open());
        let due = ptt.release(KEY, now, DELAY).expect("the delay starts");
        assert_eq!(due.at, now + DELAY);
        assert!(ptt.open(), "still sending during the delay");
        assert!(ptt.release_due(due.epoch));
        assert!(!ptt.open());
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_delay_a_release_closes_at_once() {
        let mut ptt = PushToTalk::default();
        ptt.press(KEY);
        assert_eq!(ptt.release(KEY, start(), Duration::ZERO), None);
        assert!(!ptt.open());
    }

    #[tokio::test(start_paused = true)]
    async fn key_repeat_and_duplicate_events_change_nothing() {
        let now = start();
        let mut ptt = PushToTalk::default();
        ptt.press(KEY);
        ptt.press(KEY);
        ptt.press(KEY);
        let due = ptt.release(KEY, now, DELAY).expect("one release ends it");
        assert_eq!(ptt.release(KEY, now, DELAY), None, "a second release");
        assert!(ptt.release_due(due.epoch));
        assert_eq!(
            ptt.release(KEY, now, DELAY),
            None,
            "a release with nothing held"
        );
        assert!(!ptt.open());
    }

    #[tokio::test(start_paused = true)]
    async fn pressing_again_within_the_delay_keeps_sending_and_the_old_delay_ends_nothing() {
        let now = start();
        let mut ptt = PushToTalk::default();
        ptt.press(KEY);
        let first = ptt.release(KEY, now, DELAY).unwrap();
        ptt.press(KEY);
        assert!(!ptt.release_due(first.epoch), "the first delay is past");
        assert!(ptt.open());
        let second = ptt.release(KEY, now + DELAY, DELAY).unwrap();
        assert!(!ptt.release_due(first.epoch));
        assert!(ptt.open());
        assert!(ptt.release_due(second.epoch));
        assert!(!ptt.open());
    }

    #[tokio::test(start_paused = true)]
    async fn one_source_letting_go_never_releases_another() {
        let now = start();
        let mut ptt = PushToTalk::default();
        ptt.press(KEY);
        ptt.press(GLOBAL);
        assert_eq!(ptt.release(KEY, now, DELAY), None, "the other still holds");
        assert!(ptt.open());
        ptt.cancel(KEY);
        assert!(ptt.open(), "a stale cancel of a released source");
        let due = ptt.release(GLOBAL, now, DELAY).unwrap();
        assert!(ptt.release_due(due.epoch));
        assert!(!ptt.open());
    }

    #[tokio::test(start_paused = true)]
    async fn a_cancel_skips_the_delay_the_source_started() {
        let now = start();
        let mut ptt = PushToTalk::default();
        ptt.press(KEY);
        ptt.cancel(KEY);
        assert!(!ptt.open(), "a held key lost");

        ptt.press(KEY);
        let due = ptt.release(KEY, now, DELAY).unwrap();
        ptt.cancel(GLOBAL);
        assert!(ptt.open(), "another source's cancel leaves the delay");
        ptt.cancel(KEY);
        assert!(!ptt.open(), "its own source's cancel ends it");
        assert!(!ptt.release_due(due.epoch));
    }

    #[tokio::test(start_paused = true)]
    async fn cancelling_everything_ends_holds_and_the_delay() {
        let now = start();
        let mut ptt = PushToTalk::default();
        ptt.press(KEY);
        ptt.press(GLOBAL);
        ptt.cancel_all();
        assert!(!ptt.open());
        assert_eq!(
            ptt.release(KEY, now, DELAY),
            None,
            "nothing to release after"
        );

        ptt.press(KEY);
        let due = ptt.release(KEY, now, DELAY).unwrap();
        ptt.cancel_all();
        assert!(!ptt.open());
        assert!(!ptt.release_due(due.epoch));
    }
}
