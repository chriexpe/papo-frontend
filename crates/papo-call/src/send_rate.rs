//! The call's one owner of what it sends: it takes the uplink estimate (`bandwidth_estimate.rs`),
//! sets voice's share aside first, then gives the screen its share of what is left and fits the
//! camera into the rest. Applying its decisions to the encoders and captures is `camera.rs`'s,
//! `screen.rs`'s and `send_line.rs`'s; this module knows no GStreamer and is driven with explicit
//! times, so its decisions are reproducible.
//!
//! Each publication steps on its own ladder (`send_rate/ladder.rs`). The camera keeps its frame
//! rate and steps its size down (720p, 540p, 360p, 180p, never above the source's own size); the
//! screen keeps its size, so its text stays legible, and steps its frame rate down (30, 15, 5 a
//! second, never above the source's own). Below its lowest step a publication stops sending until
//! the budget comes back.
//!
//! The allocation, in order: voice, never given to video; the screen's current step, decided on
//! all of video's budget; the camera's lowest step, before the screen takes more than its step's
//! minimum; then the screen up to its step's maximum; the camera fits into what the screen leaves
//! (what it is asked for, or what its encoder puts out when that is more). While the camera is
//! suspended, the screen leaves it what sending again needs, so it can come back. A screen starts
//! and steps up only on what leaves the camera that; a suspended camera tries again regardless of
//! the estimate only beside a screen at its highest step, and a suspended screen only beside no
//! camera or a suspended one: the screen goes first, the two never trade steps.

mod ladder;

use ladder::{Budget, Ladder, Rung};
use std::time::Instant;

/// Voice on the wire, never given to video: Opus at 48 kb/s (in-band FEC is carried inside that
/// rate), plus headers on each of its 50 packets a second (IPv4 20 + UDP 8 + RTP 12 + header
/// extensions 12 + SRTP tag 10 = 62 bytes, 24.8 kb/s), plus 10 % for Opus's variable rate.
pub(crate) const VOICE_RESERVE_BPS: u32 = 48_000 + 50 * 62 * 8 + 4_800;

/// The share of a video packet that is headers (about 60 bytes on 1 200): the encoder's target
/// is what remains of the budget.
const VIDEO_PAYLOAD_SHARE: f64 = 0.94;

/// Without an estimate, a camera alone sends at this rate, at most 360p: conservative, and the
/// rate calls used before adaptation.
pub(crate) const FIXED_BPS: u32 = 600_000;
const FIXED_HEIGHT_PX: u32 = 360;
/// Without an estimate, all video together: a screen alone sends at this rate, at 15 frames a
/// second; beside a camera it leaves the camera [`FIXED_CAMERA_BESIDE_SCREEN_BPS`] of it.
const FIXED_VIDEO_BPS: u32 = 1_200_000;
const FIXED_CAMERA_BESIDE_SCREEN_BPS: u32 = 400_000;
const FIXED_SCREEN_FRAMES_PER_SECOND: u32 = 15;

/// The camera's steps: a height and the bitrates it is sent at.
const CAMERA_LADDER: [(u32, u32, u32); 4] = [
    (720, 1_200_000, 2_500_000),
    (540, 700_000, 1_200_000),
    (360, 350_000, 700_000),
    (180, 120_000, 350_000),
];

/// The screen's steps: frames a second and the bitrates it is sent at, for a screen of up to
/// 1080p (what a capture is fitted within).
const SCREEN_LADDER: [(u32, u32, u32); 3] = [
    (30, 1_200_000, 2_500_000),
    (15, 600_000, 1_200_000),
    (5, 250_000, 600_000),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Size {
    pub width_px: u32,
    pub height_px: u32,
}

/// What a publication should send now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VideoTarget {
    Send {
        /// The size to send at; `None` for the source's own.
        size: Option<Size>,
        /// The most frames a second to send; `None` for the source's own rate.
        frames_per_second: Option<u32>,
        bitrate_bps: u32,
    },
    /// Too little bandwidth for the lowest step: nothing is sent, the publication stays on.
    Suspended,
}

/// What each encoder put out lately, in bits per second; `None` while unmeasured.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Measured {
    pub camera_bps: Option<u32>,
    pub screen_bps: Option<u32>,
}

/// What each publication should send now; `None` for one that isn't sending.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Targets {
    pub camera: Option<VideoTarget>,
    pub screen: Option<VideoTarget>,
}

/// The owner of the call's outgoing budget.
pub(crate) struct SendRate {
    /// Bits per second the uplink carries, as last estimated; `None` without an estimator.
    estimate_bps: Option<u32>,
    camera: Option<Ladder>,
    /// The size the camera sends from, while it does.
    source: Option<Size>,
    screen: Option<Ladder>,
    /// What the screen took of video's budget at the last decision.
    screen_taken_bps: u32,
}

impl SendRate {
    /// An owner for a call that does (`adapting`) or doesn't have an estimator.
    pub fn new(adapting: bool) -> Self {
        Self {
            // Until the first estimate arrives, the one the estimator starts from.
            estimate_bps: adapting.then_some(crate::bandwidth_estimate::START_BPS),
            camera: None,
            source: None,
            screen: None,
            screen_taken_bps: 0,
        }
    }

    /// The estimate can't be used for this call after all (the server's answer left out the
    /// feedback): fixed rates from now on, each publication planned anew at them.
    pub fn fixed(&mut self) {
        if self.estimate_bps.take().is_some() {
            self.camera = self.source.map(|source| camera_ladder(source, None));
            if self.screen.is_some() {
                self.screen = Some(screen_ladder(None));
            }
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
        let left = self
            .video_bps()
            .map(|video| video.saturating_sub(self.screen_taken_bps));
        self.camera = source.map(|source| camera_ladder(source, left));
    }

    /// The screen started sending (`true`), or stopped.
    pub fn screen(&mut self, sending: bool) {
        if sending == self.screen.is_some() {
            return;
        }
        let camera_needs_bps = self.camera.as_ref().map_or(0, Ladder::needs_bps);
        let beside = self
            .video_bps()
            .map(|video| video.saturating_sub(camera_needs_bps));
        self.screen = sending.then(|| screen_ladder(beside));
        if !sending {
            self.screen_taken_bps = 0;
        }
    }

    /// What each publication should send at `now`, given what its encoder put out lately.
    pub fn decide(&mut self, now: Instant, measured: Measured) -> Targets {
        let video = self.video_bps();
        let screen = self.decide_screen(now, video, measured.screen_bps);
        self.screen_taken_bps = match screen {
            Some(VideoTarget::Send { bitrate_bps, .. }) => {
                bitrate_bps.max(measured.screen_bps.unwrap_or(0))
            }
            _ => 0,
        };
        let camera = self.decide_camera(now, video, measured.camera_bps);
        Targets { camera, screen }
    }

    /// The screen goes first: its step on all of `video`, its rate above the step's minimum
    /// only past what the camera needs.
    fn decide_screen(
        &mut self,
        now: Instant,
        video: Option<u32>,
        encoded_bps: Option<u32>,
    ) -> Option<VideoTarget> {
        let camera_needs_bps = self.camera.as_ref().map(Ladder::needs_bps);
        // Tried regardless of the estimate only where no sending camera would pay for it.
        let may_probe = self.camera.as_ref().is_none_or(Ladder::suspended);
        let screen = self.screen.as_mut()?;
        let budget = match (video, camera_needs_bps) {
            (None, Some(_)) => Budget::Fixed(FIXED_VIDEO_BPS - FIXED_CAMERA_BESIDE_SCREEN_BPS),
            (None, None) => Budget::Fixed(FIXED_VIDEO_BPS),
            (Some(video), camera_needs_bps) => Budget::Estimated {
                keep_bps: video,
                share_bps: video.saturating_sub(camera_needs_bps.unwrap_or(0)),
            },
        };
        Some(screen.update(now, budget, encoded_bps, may_probe))
    }

    /// The camera fits into what the screen left.
    fn decide_camera(
        &mut self,
        now: Instant,
        video: Option<u32>,
        encoded_bps: Option<u32>,
    ) -> Option<VideoTarget> {
        let screen_beside = self.screen.is_some();
        // Tried regardless of the estimate only once the screen has all it can use.
        let may_probe = self.screen.as_ref().is_none_or(Ladder::at_top);
        let taken = self.screen_taken_bps;
        let camera = self.camera.as_mut()?;
        let budget = match video {
            None if screen_beside => Budget::Fixed(FIXED_CAMERA_BESIDE_SCREEN_BPS),
            None => Budget::Fixed(FIXED_BPS),
            Some(video) => {
                let left = video.saturating_sub(taken);
                Budget::Estimated {
                    keep_bps: left,
                    share_bps: left,
                }
            }
        };
        Some(camera.update(now, budget, encoded_bps, may_probe))
    }

    /// Video's budget: what's left of the estimate after voice, less video's headers. `None`
    /// without an estimator.
    fn video_bps(&self) -> Option<u32> {
        let left = self.estimate_bps?.saturating_sub(VOICE_RESERVE_BPS);
        Some(bps(f64::from(left) * VIDEO_PAYLOAD_SHARE))
    }
}

/// The camera's ladder for a `source`, starting within `budget` (`None` without an estimate).
fn camera_ladder(source: Size, budget: Option<u32>) -> Ladder {
    let rungs = camera_rungs(source);
    let fixed = rungs
        .iter()
        .position(|rung| {
            rung.size
                .is_some_and(|size| size.height_px <= FIXED_HEIGHT_PX)
        })
        .unwrap_or(rungs.len() - 1);
    Ladder::new(rungs, fixed, budget)
}

/// The screen's ladder, starting within `budget` (`None` without an estimate).
fn screen_ladder(budget: Option<u32>) -> Ladder {
    let rungs: Vec<Rung> = SCREEN_LADDER
        .iter()
        .map(|&(frames_per_second, min_bps, max_bps)| Rung {
            size: None,
            frames_per_second: Some(frames_per_second),
            min_bps,
            max_bps,
        })
        .collect();
    let fixed = rungs
        .iter()
        .position(|rung| rung.frames_per_second == Some(FIXED_SCREEN_FRAMES_PER_SECOND))
        .unwrap_or(rungs.len() - 1);
    Ladder::new(rungs, fixed, budget)
}

/// The steps for a camera of `source` size: those no taller than it, at its aspect ratio with even
/// sides; a source smaller than the lowest step is sent as it is, at the lowest step's rates.
fn camera_rungs(source: Size) -> Vec<Rung> {
    let rung = |size, min_bps, max_bps| Rung {
        size: Some(size),
        frames_per_second: None,
        min_bps,
        max_bps,
    };
    let mut rungs: Vec<Rung> = CAMERA_LADDER
        .iter()
        .filter(|(height, ..)| *height <= source.height_px)
        .map(|&(height_px, min_bps, max_bps)| {
            let width_px = even(
                u64::from(source.width_px) * u64::from(height_px)
                    / u64::from(source.height_px.max(1)),
            );
            let size = Size {
                width_px,
                height_px,
            };
            rung(size, min_bps, max_bps)
        })
        .collect();
    if rungs.is_empty() {
        let (_, min_bps, max_bps) = CAMERA_LADDER[CAMERA_LADDER.len() - 1];
        rungs.push(rung(source, min_bps, max_bps));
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

#[cfg(test)]
#[path = "send_rate_screen_tests.rs"]
mod screen_tests;
