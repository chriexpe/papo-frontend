//! Which resolution a video bitrate can carry: the highest shorter side, from the source's own
//! down a ladder of standard ones, whose floor the bitrate meets.
//!
//! Ported from `DeepShrink` (<https://github.com/deeplabua/deepshrink>, revision
//! `92af7030401b62bb166de66d579341a397512ae3`, `crates/core/src/budget.rs` `LADDER` and
//! `choose_height`), MIT licence, copyright (c) 2026 Alexander Pervushen; the licence is
//! `LICENSE-deepshrink-MIT.txt` beside this file. Changed in the port: no fallback to the
//! smallest rung when none fits (the plan is refused instead, never sent as mush); the source's
//! own shorter side is the first candidate; each floor scales with the frame's aspect and, above
//! 30 frames a second, with half the extra frame rate; integer arithmetic.

use crate::{FrameRate, VideoFacts};

/// Standard shorter sides and the H.264 bitrate below which each stops being worth sending, for
/// a 16:9 frame at 30 frames a second. The donor's heuristics, highest first.
const RUNGS: [(u32, u64); 6] = [
    (1080, 2_500_000),
    (720, 1_200_000),
    (480, 600_000),
    (360, 350_000),
    (240, 200_000),
    (144, 100_000),
];

/// The frame rate the floors are stated at, in millihertz.
const BASE_MILLIHERTZ: u64 = 30_000;

/// The highest shorter side, in pixels, at which `video` can be encoded at `bps`: its own, or a
/// standard one below it. `None` when even the lowest is beyond `bps`.
pub(super) fn highest_feasible(video: &VideoFacts, bps: u64) -> Option<u32> {
    let short = video.short_side();
    let long = video.long_side();
    if short == 0 || long == 0 {
        return None;
    }
    std::iter::once(short)
        .chain(
            RUNGS
                .iter()
                .map(|(side, _)| *side)
                .filter(|side| *side < short),
        )
        .find(|side| floor_bps(*side, short, long, video.frame_rate) <= bps)
}

/// The least bitrate a shorter side of `side` needs, for a frame shaped `short` × `long` at
/// `rate`.
fn floor_bps(side: u32, short: u32, long: u32, rate: Option<FrameRate>) -> u64 {
    // The nearest standard side at or below `side`, its floor scaled by area to `side`.
    let (rung, rung_bps) = RUNGS
        .iter()
        .copied()
        .find(|(rung, _)| *rung <= side)
        .unwrap_or(RUNGS[RUNGS.len() - 1]);
    let side = u128::from(side);
    let rung = u128::from(rung);
    // Area at this aspect against a 16:9 frame of the same shorter side: long·9 / (short·16).
    let mut bps = u128::from(rung_bps) * side * side / (rung * rung);
    bps = bps * u128::from(long) * 9 / (u128::from(short) * 16);
    let millihertz = rate.map_or(BASE_MILLIHERTZ, FrameRate::millihertz);
    if millihertz > BASE_MILLIHERTZ {
        // Half the extra rate: 60 frames a second need 1.5 times the bits, not twice.
        let extra = u128::from(millihertz - BASE_MILLIHERTZ);
        bps = bps * (2 * u128::from(BASE_MILLIHERTZ) + extra) / (2 * u128::from(BASE_MILLIHERTZ));
    }
    u64::try_from(bps).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    //! The donor's choices where they still apply, and the changes: no smallest-rung fallback,
    //! the source's own size first, aspect and frame rate.

    use super::*;
    use crate::VideoCoding;

    fn video(width: u32, height: u32, fps: u32) -> VideoFacts {
        let mut video = VideoFacts::new(VideoCoding::H264, width, height);
        video.frame_rate = FrameRate::new(fps, 1);
        video
    }

    #[test]
    fn enough_bitrate_keeps_the_source_resolution() {
        assert_eq!(
            highest_feasible(&video(1920, 1080, 30), 4_000_000),
            Some(1080)
        );
        // Never upscales: a 720p source stays 720p.
        assert_eq!(
            highest_feasible(&video(1280, 720, 30), 5_000_000),
            Some(720)
        );
    }

    #[test]
    fn a_low_bitrate_steps_down_the_ladder() {
        // The donor's vector: 800 kbit/s only clears the 480 rung.
        assert_eq!(highest_feasible(&video(1920, 1080, 30), 800_000), Some(480));
    }

    #[test]
    fn too_little_for_any_rung_is_none_not_the_smallest() {
        // The donor fell back to 144p here; the plan refuses instead.
        assert_eq!(highest_feasible(&video(1920, 1080, 30), 10_000), None);
    }

    #[test]
    fn portrait_video_uses_its_shorter_side() {
        assert_eq!(
            highest_feasible(&video(1080, 1920, 30), 4_000_000),
            Some(1080)
        );
        assert_eq!(highest_feasible(&video(1080, 1920, 30), 800_000), Some(480));
    }

    #[test]
    fn sixty_frames_need_half_again_the_bits() {
        assert_eq!(
            floor_bps(1080, 1080, 1920, FrameRate::new(60, 1)),
            3_750_000
        );
        assert_eq!(
            highest_feasible(&video(1920, 1080, 60), 3_000_000),
            Some(720)
        );
        assert_eq!(
            highest_feasible(&video(1920, 1080, 30), 3_000_000),
            Some(1080)
        );
    }

    #[test]
    fn a_source_between_rungs_scales_from_the_one_below() {
        // 2560 × 1440: 2.5 Mbit/s × (1440 / 1080)² ≈ 4.44 Mbit/s.
        assert_eq!(floor_bps(1440, 1440, 2560, None), 4_444_444);
        assert_eq!(
            highest_feasible(&video(2560, 1440, 30), 4_000_000),
            Some(1080)
        );
    }

    #[test]
    fn an_empty_frame_is_never_feasible() {
        assert_eq!(highest_feasible(&video(0, 0, 30), u64::MAX), None);
    }
}
