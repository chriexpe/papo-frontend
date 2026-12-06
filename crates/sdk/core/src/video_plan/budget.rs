//! Bitrate budgeting for a size ceiling: the bits a target leaves for video once audio and the
//! container are paid for, and the correction after an encode came out too large.
//!
//! Ported from `DeepShrink` (<https://github.com/deeplabua/deepshrink>, revision
//! `92af7030401b62bb166de66d579341a397512ae3`, `crates/core/src/budget.rs` `video_bitrate_bps`
//! and `crates/core/src/engine/plan.rs` `corrected_bitrate`), MIT licence, copyright (c) 2026
//! Alexander Pervushen; the licence is `LICENSE-deepshrink-MIT.txt` beside this file. Changed in
//! the port: checked integer arithmetic over microseconds instead of floating seconds, and the
//! correction leaves the fixed audio out of the proportion (`(target − audio) / (size − audio)`)
//! rather than scaling the whole file.

/// Container and muxing overhead reserved from a target, in thousandths (2 %).
pub(super) const CONTAINER_OVERHEAD_PERMILLE: u64 = 20;

/// Below this video bitrate an encode is not worth making: the plan is refused instead.
pub(super) const MIN_VIDEO_BPS: u64 = 60_000;

/// Headroom taken from a corrected bitrate, in thousandths (3 %).
const CORRECTION_HEADROOM_PERMILLE: u64 = 30;

const MICROS_PER_SECOND: u128 = 1_000_000;

/// The video bits per second that fit `target_bytes` over `duration_us`, after `audio_bps` and
/// the container's share; `None` when nothing is left for video.
pub(super) fn video_bitrate_bps(
    target_bytes: u64,
    duration_us: u64,
    audio_bps: u64,
) -> Option<u64> {
    if duration_us == 0 {
        return None;
    }
    let usable_bits = u128::from(target_bytes)
        .checked_mul(8)?
        .checked_mul(u128::from(1000 - CONTAINER_OVERHEAD_PERMILLE))?
        / 1000;
    let audio_bits =
        u128::from(audio_bps).checked_mul(u128::from(duration_us))? / MICROS_PER_SECOND;
    let video_bits = usable_bits
        .checked_sub(audio_bits)
        .filter(|bits| *bits > 0)?;
    let bps = video_bits.checked_mul(MICROS_PER_SECOND)? / u128::from(duration_us);
    u64::try_from(bps).ok()
}

/// The bytes `bps` bits per second fill over `duration_us`, plus the container's share.
pub(super) fn bytes_for(bps: u64, duration_us: u64) -> u64 {
    let bits = u128::from(bps) * u128::from(duration_us) / MICROS_PER_SECOND;
    let bytes = bits / 8 * u128::from(1000 + CONTAINER_OVERHEAD_PERMILLE) / 1000;
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

/// The video bitrate for a second encode after one of `video_bps` came out at `size_bytes`
/// against `target_bytes`, `audio_bytes` of which are the audio it carries unchanged: scaled
/// down in proportion, with 3 % headroom. `None` below [`MIN_VIDEO_BPS`], or when the audio
/// alone fills the target.
pub(super) fn corrected_bitrate(
    video_bps: u64,
    target_bytes: u64,
    size_bytes: u64,
    audio_bytes: u64,
) -> Option<u64> {
    let room = target_bytes
        .checked_sub(audio_bytes)
        .filter(|room| *room > 0)?;
    let used = size_bytes
        .checked_sub(audio_bytes)
        .filter(|used| *used > 0)?;
    let scaled = u128::from(video_bps) * u128::from(room) / u128::from(used);
    let corrected = scaled * u128::from(1000 - CORRECTION_HEADROOM_PERMILLE) / 1000;
    u64::try_from(corrected)
        .ok()
        .filter(|bps| *bps >= MIN_VIDEO_BPS && *bps < video_bps)
}

#[cfg(test)]
mod tests {
    //! The donor's vectors, at microsecond precision, and the audio-aware correction.

    use super::*;

    #[test]
    fn video_bitrate_subtracts_audio_and_overhead() {
        // DeepShrink's vector: 8 MB, 60 s, 128 kbit/s audio ≈ 917 333 bit/s.
        let bps = video_bitrate_bps(8_000_000, 60_000_000, 128_000).unwrap();
        assert!((916_000..=918_000).contains(&bps), "got {bps}");
    }

    #[test]
    fn video_bitrate_is_none_when_audio_eats_the_budget() {
        assert_eq!(video_bitrate_bps(100_000, 600_000_000, 128_000), None);
        assert_eq!(video_bitrate_bps(1_000_000, 0, 0), None);
    }

    #[test]
    fn huge_inputs_do_not_overflow() {
        assert!(video_bitrate_bps(u64::MAX, 1, 0).is_none());
        assert_eq!(bytes_for(u64::MAX, u64::MAX), u64::MAX);
    }

    #[test]
    fn the_bitrate_planned_fills_no_more_than_the_target() {
        let target = 25 * 1024 * 1024;
        let duration = 95_500_000;
        let bps = video_bitrate_bps(target, duration, 128_000).unwrap();
        assert!(bytes_for(bps + 128_000, duration) <= target);
    }

    #[test]
    fn an_overshoot_is_corrected_without_scaling_the_audio() {
        // 12 MB for a 10 MB target, 1 MB of which is audio: (10 − 1) / (12 − 1) × 0.97.
        assert_eq!(
            corrected_bitrate(4_000_000, 10_000_000, 12_000_000, 1_000_000),
            Some(3_174_545)
        );
        // DeepShrink's own vector with no audio: 4 Mbit/s × 10/12 × 0.97.
        assert_eq!(
            corrected_bitrate(4_000_000, 10_000_000, 12_000_000, 0),
            Some(3_233_333)
        );
    }

    #[test]
    fn a_correction_below_the_floor_or_upwards_is_refused() {
        assert_eq!(corrected_bitrate(10_000, 1_000, 1_000_000, 0), None);
        assert_eq!(corrected_bitrate(1_000_000, 10_000, 10_000, 10_000), None);
        assert_eq!(corrected_bitrate(1_000_000, 2_000, 1_000, 0), None);
    }
}
