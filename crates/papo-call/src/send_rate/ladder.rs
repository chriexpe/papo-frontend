//! One publication's steps down and up as its budget moves (`send_rate.rs` gives it the budget):
//! a ladder of rungs, each a size and frame rate with the bitrates it is sent at, highest first.
//! The camera's rungs step its size and keep its frame rate; the screen's keep its size and step
//! its frame rate. Below the lowest rung the publication stops sending until the budget comes
//! back.
//!
//! It steps down at once and up only after the budget has allowed it for a while, longer each time
//! a step up had to be undone. An encoder that keeps putting out more than its budget is stepped
//! down too: a target is a request, not a guarantee (measured: on detailed content every encoder
//! overshoots low targets at 720p). Owns the hysteresis; what the budget is, is the owner's.

use super::{Size, VideoTarget, bps};
use std::time::{Duration, Instant};

/// How long the budget must allow the next step up before taking it, at first and at most.
const UP_HOLD: Duration = Duration::from_secs(5);
const UP_HOLD_MAX: Duration = Duration::from_secs(40);
/// A step undone this soon after it was taken doubles the wait before taking it again (steps up
/// and sending again after a suspension are counted apart); a step up, or sending again, that
/// holds this long resets its wait.
const OSCILLATION: Duration = Duration::from_secs(10);
const SETTLED: Duration = Duration::from_secs(30);
/// The next step up needs this much more than its own minimum.
pub(super) const UP_MARGIN: f64 = 1.2;
/// Sending again after a suspension needs this much more than the lowest step's minimum, for
/// this long at first.
const RESUME_MARGIN: f64 = 1.5;
const RESUME_HOLD: Duration = Duration::from_secs(3);
/// A suspended publication also tries its lowest step after this many resume holds, whatever the
/// estimate, when the owner lets it: with little else to send, the estimator grows by a few
/// kilobits a second (measured: 87 → 287 kb/s over 32 s on a free 3 Mb/s link), and only sending
/// more shows it what the link carries. A try that fails is a step undone, so the next waits
/// twice as long.
const PROBE_AFTER_HOLDS: u32 = 2;
/// Longest wait before a suspended publication probes the link again: `resume_hold` doubles up
/// to [`UP_HOLD_MAX`], so without its own cap `resume_hold * PROBE_AFTER_HOLDS` would reach 80 s
/// and leave video blank for over a minute after congestion clears.
const PROBE_MAX: Duration = Duration::from_secs(24);
/// After a step up, or sending again, the target stays at what allowed it for this long before
/// following the budget: a new step's first frames (a keyframe at a larger size) are its largest.
const SETTLE: Duration = Duration::from_secs(5);
/// An encoder putting out this much more than its budget (or its target, when that is higher)
/// for this long is stepped down.
const OVERSHOOT: f64 = 1.3;
const OVERSHOOT_HOLD: Duration = Duration::from_secs(4);

/// One step of a ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rung {
    /// The size sent at; `None` for the source's own.
    pub size: Option<Size>,
    /// The most frames a second sent; `None` for the source's own rate.
    pub frames_per_second: Option<u32>,
    pub min_bps: u32,
    pub max_bps: u32,
}

/// What a publication may spend now, in bits per second.
#[derive(Clone, Copy, Debug)]
pub(super) enum Budget {
    /// Without an estimator: the ladder's fixed rung, at this rate.
    Fixed(u32),
    /// From the estimate. `keep_bps` keeps the current rung: below it, the publication steps
    /// down. `share_bps`, at most `keep_bps`, is what it is sent at within its rung and what a
    /// step up, or sending again, needs: less than `keep_bps` when the rest goes first to
    /// another publication's floor.
    Estimated { keep_bps: u32, share_bps: u32 },
}

pub(super) struct Ladder {
    /// Highest first.
    rungs: Vec<Rung>,
    /// The rung sent at without an estimator.
    fixed: usize,
    /// Index into `rungs`, or `None` while suspended.
    current: Option<usize>,
    /// Since when the budget has allowed the next step up, or sending again.
    up_allowed_since: Option<Instant>,
    /// Since when the encoder has put out more than its target allows.
    overshoot_since: Option<Instant>,
    up_hold: Duration,
    resume_hold: Duration,
    /// When the step up, and the sending again, now standing were taken (`None` once undone).
    last_up: Option<Instant>,
    last_resume: Option<Instant>,
    /// Until when the publication, just sent again, isn't suspended by the budget: the estimate
    /// only grows once more is sent.
    resumed_until: Option<Instant>,
    /// Until when the step just taken keeps its starting target.
    settling_until: Option<Instant>,
    /// Since when the publication has been suspended.
    suspended_at: Option<Instant>,
}

impl Ladder {
    /// Starts on the highest rung `budget` covers (the `fixed` rung without an estimate), and
    /// never suspended: the first frames must go out. `rungs` is not empty.
    pub fn new(rungs: Vec<Rung>, fixed: usize, budget: Option<u32>) -> Self {
        let lowest = rungs.len() - 1;
        let current = match budget {
            Some(budget) => rungs
                .iter()
                .position(|rung| rung.min_bps <= budget)
                .unwrap_or(lowest),
            None => fixed.min(lowest),
        };
        Self {
            rungs,
            fixed: fixed.min(lowest),
            current: Some(current),
            up_allowed_since: None,
            overshoot_since: None,
            up_hold: UP_HOLD,
            resume_hold: RESUME_HOLD,
            last_up: None,
            last_resume: None,
            resumed_until: None,
            settling_until: None,
            suspended_at: None,
        }
    }

    /// The least it needs now: its lowest rung's minimum while it sends; while suspended, what
    /// sending again needs (that minimum with its margin).
    pub fn needs_bps(&self) -> u32 {
        let floor = self.rungs[self.rungs.len() - 1].min_bps;
        if self.current.is_some() {
            floor
        } else {
            bps(f64::from(floor) * RESUME_MARGIN)
        }
    }

    /// Whether it is suspended: nothing is sent.
    pub fn suspended(&self) -> bool {
        self.current.is_none()
    }

    /// Whether it sends at its highest rung.
    pub fn at_top(&self) -> bool {
        self.current == Some(0)
    }

    /// What to send at `now` within `budget`, given what the encoder put out lately (`None`
    /// while unmeasured). A suspended publication tries its lowest rung regardless of the
    /// estimate only if `may_probe`.
    pub fn update(
        &mut self,
        now: Instant,
        budget: Budget,
        encoded_bps: Option<u32>,
        may_probe: bool,
    ) -> VideoTarget {
        let (budget, share) = match budget {
            Budget::Fixed(bps) => return self.fixed_target(bps),
            Budget::Estimated {
                keep_bps,
                share_bps,
            } => (keep_bps, share_bps.min(keep_bps)),
        };
        let held_for = |taken: Option<Instant>| {
            taken.is_some_and(|taken| now.duration_since(taken) >= SETTLED)
        };
        if held_for(self.last_up) {
            self.up_hold = UP_HOLD;
        }
        if held_for(self.last_resume) {
            self.resume_hold = RESUME_HOLD;
        }
        let lowest = self.rungs.len() - 1;
        match self.current {
            None => {
                let resume = bps(f64::from(self.rungs[lowest].min_bps) * RESUME_MARGIN);
                let probe_wait = (self.resume_hold * PROBE_AFTER_HOLDS).min(PROBE_MAX);
                let probe = may_probe
                    && self
                        .suspended_at
                        .is_some_and(|at| now.duration_since(at) >= probe_wait);
                if self.held(now, share >= resume, self.resume_hold) || probe {
                    self.step(now, Some(lowest));
                }
            }
            Some(current) => {
                let fitting = self.rungs[current..]
                    .iter()
                    .position(|rung| rung.min_bps <= budget)
                    .map(|offset| current + offset);
                // Against what the link carries: a target capped below the budget (a step's
                // maximum) and exceeded within it congests nothing, and an encoder that can't
                // change size wouldn't shrink by being stepped down for it.
                let carried = self.bitrate(current, budget).max(budget);
                let overshooting = encoded_bps
                    .is_some_and(|encoded| f64::from(encoded) > f64::from(carried) * OVERSHOOT);
                if self.overshoot_since.is_none() || !overshooting {
                    self.overshoot_since = overshooting.then_some(now);
                }
                let overshot = self
                    .overshoot_since
                    .is_some_and(|since| now.duration_since(since) >= OVERSHOOT_HOLD);
                // Sending again gets its settling time before the budget can suspend it again
                // (at the lowest step, where sending again starts).
                let trying =
                    fitting.is_none() && self.resumed_until.is_some_and(|until| now < until);
                if fitting != Some(current) && !trying {
                    // The budget no longer covers this step: down at once, as far as needed.
                    self.step(now, fitting);
                } else if overshot {
                    self.step(now, (current < lowest).then_some(current + 1));
                } else if current > 0 {
                    let next = self.rungs[current - 1].min_bps;
                    let allowed = f64::from(share) >= f64::from(next) * UP_MARGIN;
                    if self.held(now, allowed, self.up_hold) {
                        self.step(now, Some(current - 1));
                    }
                }
            }
        }
        self.target(now, share)
    }

    /// Whether `allowed` has held for `hold`, counting from when it last became true.
    fn held(&mut self, now: Instant, allowed: bool, hold: Duration) -> bool {
        if !allowed {
            self.up_allowed_since = None;
            return false;
        }
        let since = *self.up_allowed_since.get_or_insert(now);
        now.duration_since(since) >= hold
    }

    fn step(&mut self, now: Instant, to: Option<usize>) {
        let soon = |taken: Option<Instant>| {
            taken.is_some_and(|taken| now.duration_since(taken) < OSCILLATION)
        };
        // An undone step counts once, however many steps down follow it.
        match (self.current, to) {
            (None, Some(_)) => {
                self.last_resume = Some(now);
                self.settling_until = Some(now + SETTLE);
                self.resumed_until = Some(now + SETTLE);
                self.suspended_at = None;
            }
            (Some(from), Some(to)) if to < from => {
                self.last_up = Some(now);
                self.settling_until = Some(now + SETTLE);
            }
            (Some(_), None) => {
                if soon(self.last_resume.take()) {
                    self.resume_hold = (self.resume_hold * 2).min(UP_HOLD_MAX);
                }
                // A step up suspended away didn't hold either.
                self.last_up = None;
                self.settling_until = None;
                self.resumed_until = None;
                self.suspended_at = Some(now);
            }
            _ => {
                if soon(self.last_up.take()) {
                    self.up_hold = (self.up_hold * 2).min(UP_HOLD_MAX);
                }
                self.settling_until = None;
                self.resumed_until = None;
            }
        }
        self.current = to;
        self.up_allowed_since = None;
        self.overshoot_since = None;
    }

    fn bitrate(&self, rung: usize, budget: u32) -> u32 {
        let rung = self.rungs[rung];
        budget.clamp(rung.min_bps, rung.max_bps)
    }

    fn target(&self, now: Instant, budget: u32) -> VideoTarget {
        let Some(current) = self.current else {
            return VideoTarget::Suspended;
        };
        let rung = self.rungs[current];
        let settling = self.settling_until.is_some_and(|until| now < until);
        let bitrate_bps = if settling {
            let start = bps(f64::from(rung.min_bps) * UP_MARGIN).min(rung.max_bps);
            self.bitrate(current, budget).min(start)
        } else {
            self.bitrate(current, budget)
        };
        VideoTarget::Send {
            size: rung.size,
            frames_per_second: rung.frames_per_second,
            bitrate_bps,
        }
    }

    /// Without an estimator: the fixed rung, at `bitrate_bps` (a ladder made without an
    /// estimate starts there and never moves).
    fn fixed_target(&self, bitrate_bps: u32) -> VideoTarget {
        let rung = self.rungs[self.fixed];
        VideoTarget::Send {
            size: rung.size,
            frames_per_second: rung.frames_per_second,
            bitrate_bps,
        }
    }
}
