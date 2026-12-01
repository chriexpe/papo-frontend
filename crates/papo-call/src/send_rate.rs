//! The call's one owner of what it sends: it takes the uplink estimate (`bandwidth_estimate.rs`),
//! sets voice's share aside first, and fits the camera into what is left. Applying its decisions
//! to the encoder and the capture is `camera.rs`'s and `camera_send.rs`'s; this module knows no
//! GStreamer and is driven with explicit times, so its decisions are reproducible.
//!
//! The camera keeps its frame rate and steps its size down a ladder (720p, 540p, 360p, 180p,
//! never above the source's own size) and its bitrate within each step, as the budget falls; below
//! the lowest step it stops sending until the budget comes back. It steps down at once and up only
//! after the budget has allowed it for a while, longer each time a step up had to be undone. An
//! encoder that keeps putting out more than its budget is stepped down too: a target is a request,
//! not a guarantee (measured: on detailed content every encoder overshoots low targets at 720p).
//!
//! Screen sharing (slice C) adds its policy here, taking its share of the video budget before the
//! camera; voice stays reserved ahead of both.

use std::time::{Duration, Instant};

/// Voice on the wire, never given to video: Opus at 48 kb/s (in-band FEC is carried inside that
/// rate), plus headers on each of its 50 packets a second (IPv4 20 + UDP 8 + RTP 12 + header
/// extensions 12 + SRTP tag 10 = 62 bytes, 24.8 kb/s), plus 10 % for Opus's variable rate.
pub(crate) const VOICE_RESERVE_BPS: u32 = 48_000 + 50 * 62 * 8 + 4_800;

/// The share of a video packet that is headers (about 60 bytes on 1 200): the encoder's target
/// is what remains of the budget.
const VIDEO_PAYLOAD_SHARE: f64 = 0.94;

/// Without an estimate the camera sends at this rate, at most 360p: conservative, and the rate
/// calls used before adaptation.
pub(crate) const FIXED_BPS: u32 = 600_000;
const FIXED_HEIGHT_PX: u32 = 360;

/// How long the budget must allow the next step up before taking it, at first and at most.
const UP_HOLD: Duration = Duration::from_secs(5);
const UP_HOLD_MAX: Duration = Duration::from_secs(40);
/// A step undone this soon after it was taken doubles the wait before taking it again (steps up
/// and sending again after a suspension are counted apart); a step up, or sending again, that
/// holds this long resets its wait.
const OSCILLATION: Duration = Duration::from_secs(10);
const SETTLED: Duration = Duration::from_secs(30);
/// The next step up needs this much more than its own minimum.
const UP_MARGIN: f64 = 1.2;
/// Sending again after a suspension needs this much more than the lowest step's minimum, for
/// this long at first.
const RESUME_MARGIN: f64 = 1.5;
const RESUME_HOLD: Duration = Duration::from_secs(3);
/// A suspended camera also tries its lowest step after this many resume holds, whatever the
/// estimate: with only voice to send, the estimator grows by a few kilobits a second (measured:
/// 87 → 287 kb/s over 32 s on a free 3 Mb/s link), and only sending more shows it what the link
/// carries. A try that fails is a step undone, so the next waits twice as long.
const PROBE_AFTER_HOLDS: u32 = 2;
/// After a step up, or sending again, the target stays at what allowed it for this long before
/// following the budget: a new step's first frames (a keyframe at a larger size) are its largest.
const SETTLE: Duration = Duration::from_secs(5);
/// An encoder putting out this much more than its budget (or its target, when that is higher)
/// for this long is stepped down.
const OVERSHOOT: f64 = 1.3;
const OVERSHOOT_HOLD: Duration = Duration::from_secs(4);

/// The camera's steps: a height and the bitrates it is sent at.
const LADDER: [(u32, u32, u32); 4] = [
    (720, 1_200_000, 2_500_000),
    (540, 700_000, 1_200_000),
    (360, 350_000, 700_000),
    (180, 120_000, 350_000),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Size {
    pub width_px: u32,
    pub height_px: u32,
}

/// One step of the camera's ladder, sized for its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rung {
    size: Size,
    min_bps: u32,
    max_bps: u32,
}

/// What the camera should send now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CameraTarget {
    Send {
        size: Size,
        bitrate_bps: u32,
    },
    /// Too little bandwidth for the lowest step: nothing is sent, the camera stays on.
    Suspended,
}

/// The owner of the call's outgoing budget.
pub(crate) struct SendRate {
    /// Bits per second the uplink carries, as last estimated; `None` without an estimator.
    estimate_bps: Option<u32>,
    camera: Option<CameraPolicy>,
    /// The size the camera sends from, while it does.
    source: Option<Size>,
}

impl SendRate {
    /// An owner for a call that does (`adapting`) or doesn't have an estimator.
    pub fn new(adapting: bool) -> Self {
        Self {
            // Until the first estimate arrives, the one the estimator starts from.
            estimate_bps: adapting.then_some(crate::bandwidth_estimate::START_BPS),
            camera: None,
            source: None,
        }
    }

    /// The estimate can't be used for this call after all (the server's answer left out the
    /// feedback): fixed rates from now on, the camera planned anew at them.
    pub fn fixed(&mut self) {
        if self.estimate_bps.take().is_some() {
            self.camera = self.source.map(|source| CameraPolicy::new(source, None));
        }
    }

    /// The uplink's last estimate in bits per second; `None` without an estimator.
    pub fn estimate_bps(&self) -> Option<u32> {
        self.estimate_bps
    }

    pub fn estimate(&mut self, bps: u32) {
        if self.estimate_bps.is_some() {
            self.estimate_bps = Some(bps);
        }
    }

    /// The camera started sending frames of `source` size, or stopped (`None`).
    pub fn camera(&mut self, source: Option<Size>) {
        self.source = source;
        self.camera = source.map(|source| CameraPolicy::new(source, self.video_bps()));
    }

    /// What the camera should send at `now`, given what its encoder put out lately, in bits per
    /// second (`None` while unmeasured); `None` when it isn't sending.
    pub fn update(&mut self, now: Instant, encoded_bps: Option<u32>) -> Option<CameraTarget> {
        let budget = self.video_bps();
        Some(self.camera.as_mut()?.update(now, budget, encoded_bps))
    }

    /// The camera's budget: what's left of the estimate after voice, less video's headers.
    /// `None` without an estimator.
    fn video_bps(&self) -> Option<u32> {
        let left = self.estimate_bps?.saturating_sub(VOICE_RESERVE_BPS);
        Some(bps(f64::from(left) * VIDEO_PAYLOAD_SHARE))
    }
}

struct CameraPolicy {
    /// Highest first; the source's own size when it is smaller than the lowest.
    rungs: Vec<Rung>,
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
    /// Until when the camera, just sent again, isn't suspended by the budget: the estimate only
    /// grows once more is sent.
    resumed_until: Option<Instant>,
    /// Until when the step just taken keeps its starting target.
    settling_until: Option<Instant>,
    /// Since when the camera has been suspended.
    suspended_at: Option<Instant>,
}

impl CameraPolicy {
    /// Starts on the highest step `budget` covers (the fixed step without an estimate), and
    /// never suspended: the first frames must go out.
    fn new(source: Size, budget: Option<u32>) -> Self {
        let rungs = ladder(source);
        let lowest = rungs.len() - 1;
        let current = match budget {
            Some(budget) => rungs
                .iter()
                .position(|rung| rung.min_bps <= budget)
                .unwrap_or(lowest),
            None => rungs
                .iter()
                .position(|rung| rung.size.height_px <= FIXED_HEIGHT_PX)
                .unwrap_or(lowest),
        };
        Self {
            rungs,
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

    fn update(
        &mut self,
        now: Instant,
        budget: Option<u32>,
        encoded_bps: Option<u32>,
    ) -> CameraTarget {
        let Some(budget) = budget else {
            return self.target(now, None);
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
                let probe = self.suspended_at.is_some_and(|at| {
                    now.duration_since(at) >= self.resume_hold * PROBE_AFTER_HOLDS
                });
                if self.held(now, budget >= resume, self.resume_hold) || probe {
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
                    let allowed = f64::from(budget) >= f64::from(next) * UP_MARGIN;
                    if self.held(now, allowed, self.up_hold) {
                        self.step(now, Some(current - 1));
                    }
                }
            }
        }
        self.target(now, Some(budget))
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

    fn target(&self, now: Instant, budget: Option<u32>) -> CameraTarget {
        let Some(current) = self.current else {
            return CameraTarget::Suspended;
        };
        let rung = self.rungs[current];
        let settling = self.settling_until.is_some_and(|until| now < until);
        let bitrate_bps = match budget {
            None => FIXED_BPS,
            Some(budget) if settling => {
                let start = bps(f64::from(rung.min_bps) * UP_MARGIN).min(rung.max_bps);
                self.bitrate(current, budget).min(start)
            }
            Some(budget) => self.bitrate(current, budget),
        };
        CameraTarget::Send {
            size: rung.size,
            bitrate_bps,
        }
    }
}

/// The steps for a camera of `source` size: those no taller than it, at its aspect ratio with even
/// sides; a source smaller than the lowest step is sent as it is, at the lowest step's rates.
fn ladder(source: Size) -> Vec<Rung> {
    let mut rungs: Vec<Rung> = LADDER
        .iter()
        .filter(|(height, ..)| *height <= source.height_px)
        .map(|&(height_px, min_bps, max_bps)| Rung {
            size: Size {
                width_px: even(
                    u64::from(source.width_px) * u64::from(height_px)
                        / u64::from(source.height_px.max(1)),
                ),
                height_px,
            },
            min_bps,
            max_bps,
        })
        .collect();
    if rungs.is_empty() {
        let (_, min_bps, max_bps) = LADDER[LADDER.len() - 1];
        rungs.push(Rung {
            size: source,
            min_bps,
            max_bps,
        });
    }
    rungs
}

fn even(value: u64) -> u32 {
    u32::try_from(value & !1).unwrap_or(u32::MAX - 1)
}

fn bps(value: f64) -> u32 {
    // Rates are non-negative and far below u32::MAX.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let bps = value.max(0.0).min(f64::from(u32::MAX)) as u32;
    bps
}

#[cfg(test)]
#[path = "send_rate_tests.rs"]
mod tests;
