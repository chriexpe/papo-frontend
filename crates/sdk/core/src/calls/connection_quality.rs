//! How good the call's connection is: the engine's measurements over each statistics window
//! ([`ConnectionMetrics`]) and the classification the call shows ([`ConnectionQuality`]), with
//! hysteresis so it doesn't flicker. It only judges a connected transport: a dropped one is
//! Reconnecting, which says more and is reported apart (the transport state).
//!
//! A window is bad when any measured value is at or past its weak threshold, good when every
//! measured value is under its recovery threshold, and neither in between or when nothing was
//! measured; an unmeasured value never counts as healthy. The call turns Weak after
//! [`BAD_WINDOWS`] bad windows in a row and Good again after [`GOOD_WINDOWS`] good ones; the first
//! good window of a connection makes it Good at once. With the engine's 2 s windows, that is 4 s
//! to say Weak and 6 s to take it back.
//!
//! Thresholds, for voice (the call's always-present line): received or sent loss of 5 % (Opus
//! with in-band FEC conceals a few percent), a round trip of 500 ms (twice the 250 ms beyond
//! which a conversation starts to talk over itself), and receive jitter of 60 ms (beyond the
//! jitter buffer's usual depth). Recovery needs under 2 %, 350 ms and 40 ms. Measured through the
//! real server (2026-12-01, papo-call's 2 s windows of about 100 voice packets, so ±2 % of
//! noise): a clean link reads 0 ‰ and 1–2 ms; 2 % loss reads 0–50 ‰ and never twice in a row at
//! 50; 5 % reaches 70–90 ‰ in consecutive windows; 10 % reads 40–180 ‰; a downlink capped below
//! what is sent reads 55–190 ‰ with 50–85 ms of jitter; 300 ms of added delay reads a 303–325 ms
//! round trip. Voice stayed continuous through 10 % loss (longest gap 84 ms), so Weak at 5 %
//! warns of degraded voice before it breaks up.

/// The engine's measurements over one statistics window, each `None` when it couldn't be
/// measured in that window (no packets, no receiver report yet, a counter reset).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ConnectionMetrics {
    /// The round trip to the server, in milliseconds.
    pub round_trip_ms: Option<u32>,
    /// Voice packets the server reported lost of those sent, in thousandths.
    pub sent_loss_permille: Option<u16>,
    /// Voice packets lost of those expected from the server, in thousandths: the least lossy
    /// of the people heard, so one person's own bad uplink doesn't count as yours when others
    /// arrive fine (with one person heard, theirs and yours can't be told apart).
    pub received_loss_permille: Option<u16>,
    /// Interarrival jitter of the voice received, in milliseconds (the least of the people
    /// heard).
    pub received_jitter_ms: Option<u32>,
    /// Everything the call sent, in bits per second.
    pub sent_bps: Option<u32>,
    /// What the uplink is estimated to carry, in bits per second, while adaptation is active.
    pub estimate_bps: Option<u32>,
}

impl ConnectionMetrics {
    /// Metrics as measured: for the media engine, which reports them.
    #[must_use]
    pub fn new(
        round_trip_ms: Option<u32>,
        (sent_loss_permille, received_loss_permille): (Option<u16>, Option<u16>),
        received_jitter_ms: Option<u32>,
        (sent_bps, estimate_bps): (Option<u32>, Option<u32>),
    ) -> Self {
        Self {
            round_trip_ms,
            sent_loss_permille,
            received_loss_permille,
            received_jitter_ms,
            sent_bps,
            estimate_bps,
        }
    }
}

/// How the call's connection is doing while connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ConnectionQuality {
    /// Nothing measured is past the thresholds.
    Good,
    /// Voice is likely breaking up or lagging: "Weak connection".
    Weak,
}

/// Bad windows in a row that make the call Weak, and good ones that make it Good again.
pub(crate) const BAD_WINDOWS: u8 = 2;
pub(crate) const GOOD_WINDOWS: u8 = 3;

const WEAK_LOSS_PERMILLE: u32 = 50;
const GOOD_LOSS_PERMILLE: u32 = 20;
const WEAK_ROUND_TRIP_MS: u32 = 500;
const GOOD_ROUND_TRIP_MS: u32 = 350;
const WEAK_JITTER_MS: u32 = 60;
const GOOD_JITTER_MS: u32 = 40;

/// What one window says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Window {
    Bad,
    Good,
    /// Between the thresholds, or nothing measured.
    Unclear,
}

/// One measured value with its weak and recovery thresholds.
struct Measure {
    value: u32,
    weak: u32,
    good: u32,
}

fn judge(metrics: &ConnectionMetrics) -> Window {
    let loss = |permille: Option<u16>| {
        permille.map(|loss| Measure {
            value: u32::from(loss),
            weak: WEAK_LOSS_PERMILLE,
            good: GOOD_LOSS_PERMILLE,
        })
    };
    let measured: Vec<Measure> = [
        loss(metrics.sent_loss_permille),
        loss(metrics.received_loss_permille),
        metrics.round_trip_ms.map(|value| Measure {
            value,
            weak: WEAK_ROUND_TRIP_MS,
            good: GOOD_ROUND_TRIP_MS,
        }),
        metrics.received_jitter_ms.map(|value| Measure {
            value,
            weak: WEAK_JITTER_MS,
            good: GOOD_JITTER_MS,
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    if measured.iter().any(|measure| measure.value >= measure.weak) {
        Window::Bad
    } else if !measured.is_empty() && measured.iter().all(|measure| measure.value < measure.good) {
        Window::Good
    } else {
        Window::Unclear
    }
}

/// The classification across windows, for one connection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct QualityTracker {
    quality: Option<ConnectionQuality>,
    bad_in_row: u8,
    good_in_row: u8,
}

impl QualityTracker {
    /// Takes one window's `metrics`; the quality after it (`None` until a window was clear).
    pub fn window(&mut self, metrics: &ConnectionMetrics) -> Option<ConnectionQuality> {
        match judge(metrics) {
            Window::Bad => {
                self.good_in_row = 0;
                self.bad_in_row = self.bad_in_row.saturating_add(1);
                if self.bad_in_row >= BAD_WINDOWS {
                    self.quality = Some(ConnectionQuality::Weak);
                }
            }
            Window::Good => {
                self.bad_in_row = 0;
                self.good_in_row = self.good_in_row.saturating_add(1);
                let recovered = self.good_in_row >= GOOD_WINDOWS;
                if self.quality.is_none() || recovered {
                    self.quality = Some(ConnectionQuality::Good);
                }
            }
            Window::Unclear => {
                self.bad_in_row = 0;
                self.good_in_row = 0;
            }
        }
        self.quality
    }

    /// The quality so far.
    pub fn quality(self) -> Option<ConnectionQuality> {
        self.quality
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(round_trip_ms: u32, loss_permille: u16, jitter_ms: u32) -> ConnectionMetrics {
        ConnectionMetrics::new(
            Some(round_trip_ms),
            (Some(loss_permille), Some(loss_permille)),
            Some(jitter_ms),
            (Some(100_000), None),
        )
    }

    fn after(windows: &[ConnectionMetrics]) -> Option<ConnectionQuality> {
        let mut tracker = QualityTracker::default();
        windows
            .iter()
            .fold(None, |_, metrics| tracker.window(metrics))
    }

    #[test]
    fn a_clean_connection_is_good_from_its_first_window() {
        assert_eq!(after(&[window(30, 0, 2)]), Some(ConnectionQuality::Good));
    }

    #[test]
    fn one_bad_window_is_not_weak_but_two_in_a_row_are() {
        let clean = window(30, 0, 2);
        let lossy = window(30, 80, 2);
        assert_eq!(after(&[clean, lossy]), Some(ConnectionQuality::Good));
        assert_eq!(
            after(&[clean, lossy, clean, lossy]),
            Some(ConnectionQuality::Good)
        );
        assert_eq!(after(&[clean, lossy, lossy]), Some(ConnectionQuality::Weak));
    }

    #[test]
    fn each_measure_alone_can_make_it_weak() {
        let clean = window(30, 0, 2);
        for bad in [window(600, 0, 2), window(30, 60, 2), window(30, 0, 80)] {
            assert_eq!(
                after(&[clean, bad, bad]),
                Some(ConnectionQuality::Weak),
                "{bad:?}"
            );
        }
        let sent_only =
            ConnectionMetrics::new(Some(30), (Some(70), Some(0)), Some(2), (None, None));
        assert_eq!(
            after(&[clean, sent_only, sent_only]),
            Some(ConnectionQuality::Weak)
        );
    }

    #[test]
    fn weak_takes_three_good_windows_to_clear_and_in_between_holds() {
        let lossy = window(30, 80, 2);
        let clean = window(30, 0, 2);
        // 3 % loss: past the recovery threshold, short of the weak one.
        let middling = window(30, 30, 2);
        let weak = [lossy, lossy];
        assert_eq!(
            after(&[&weak[..], &[clean, clean]].concat()),
            Some(ConnectionQuality::Weak)
        );
        assert_eq!(
            after(&[&weak[..], &[clean, clean, middling, clean]].concat()),
            Some(ConnectionQuality::Weak)
        );
        assert_eq!(
            after(&[&weak[..], &[clean, clean, clean]].concat()),
            Some(ConnectionQuality::Good)
        );
    }

    #[test]
    fn nothing_measured_is_never_healthy() {
        let nothing = ConnectionMetrics::default();
        assert_eq!(after(&[nothing, nothing]), None);
        let lossy = window(30, 80, 2);
        assert_eq!(
            after(&[lossy, lossy, nothing, nothing, nothing]),
            Some(ConnectionQuality::Weak)
        );
    }

    /// The receiver's windows measured through the real server under 2 %, 5 % and 10 % uplink
    /// loss, then none (2026-12-01): 2 % never turns it Weak, 5 % and 10 % do, and it is Good
    /// again three windows after the loss stops.
    #[test]
    fn measured_loss_turns_weak_from_five_percent_and_clears_after_it_stops() {
        let received = |permille| {
            ConnectionMetrics::new(Some(1), (Some(0), Some(permille)), Some(1), (None, None))
        };
        let mut tracker = QualityTracker::default();
        let mut run = |windows: &[u16]| {
            windows
                .iter()
                .map(|&permille| tracker.window(&received(permille)))
                .collect::<Vec<_>>()
        };
        let two_percent = run(&[0, 10, 30, 10, 10, 10, 0, 30]);
        assert!(
            two_percent
                .iter()
                .all(|quality| *quality == Some(ConnectionQuality::Good))
        );
        let five_percent = run(&[20, 70, 80, 50, 20, 50, 10, 20, 20, 40]);
        assert_eq!(five_percent[2], Some(ConnectionQuality::Weak));
        let ten_percent = run(&[70, 130, 40, 160, 140, 140, 90, 100, 60, 110]);
        assert!(
            ten_percent
                .iter()
                .all(|quality| *quality == Some(ConnectionQuality::Weak))
        );
        let clean = run(&[60, 0, 0, 0, 0]);
        assert_eq!(
            clean,
            [
                Some(ConnectionQuality::Weak),
                Some(ConnectionQuality::Weak),
                Some(ConnectionQuality::Weak),
                Some(ConnectionQuality::Good),
                Some(ConnectionQuality::Good),
            ]
        );
    }
}
