//! A video's frame rate lowered for a smaller file or Fit's choice: at most 30 a second in the
//! source's own cadence, frames dropped and never added. A measured average is read as the
//! standard rate it is, so a recording's 59.997 halves to 30.

use crate::{AttachmentEdit, FrameCap, FrameRate, MediaFacts};

/// The highest rate this many frames a second in its own cadence stays at or under, in
/// millihertz: a hair over 30, so 30 000/1001 and 30 themselves count as within it.
const FRAME_RATE_CAP_MILLIHERTZ: u64 = 30_500;

/// The lowest rate a cap may come to, in millihertz: halving a constant 35 frames a second to
/// 17.5 costs more motion than it saves bytes, so such a source keeps its rate.
const MIN_CAPPED_MILLIHERTZ: u64 = 23_500;

/// A variable-rate source's least gap between kept frames, in microseconds: a hair under 1/30 s,
/// for its timestamps' own jitter.
const VARIABLE_MIN_GAP_US: u64 = 32_667;

/// At most 30 frames a second in the source's own cadence: its rate divided by the least whole
/// number that brings it under (60 → 30, 60 000/1001 → 30 000/1001, 50 → 25, 48 → 24, 120 →
/// 30); a variable rate is capped at 30. `None` for a source already at 30 or less, one whose
/// cap would fall under 23.5, or of no known rate: nothing is ever added.
#[must_use]
pub fn frame_rate_cap(facts: &MediaFacts) -> Option<FrameCap> {
    let video = facts.video.as_ref()?;
    let rate = nominal(video.frame_rate?);
    let millihertz = rate.millihertz();
    if millihertz <= FRAME_RATE_CAP_MILLIHERTZ {
        return None;
    }
    if video.variable_frame_rate {
        let gap = u32::try_from(VARIABLE_MIN_GAP_US).ok()?;
        return Some(FrameCap::new(FrameRate::new(30, 1)?, gap));
    }
    let divisor = millihertz.div_ceil(FRAME_RATE_CAP_MILLIHERTZ);
    if millihertz / divisor < MIN_CAPPED_MILLIHERTZ {
        return None;
    }
    let denominator = u64::from(rate.denominator).checked_mul(divisor)?;
    let capped = FrameRate::new(rate.numerator, u32::try_from(denominator).ok()?)?;
    // (divisor − ½) source frames: (2·divisor − 1)·denominator / (2·numerator) seconds.
    let gap_us = (2 * divisor - 1) * u64::from(rate.denominator) * 1_000_000
        / (2 * u64::from(rate.numerator));
    Some(FrameCap::new(capped, u32::try_from(gap_us).ok()?))
}

/// The standard rates a measured average is read as when within [`NOMINAL_TOLERANCE_PERMILLE`]
/// of one: a recording's 59.997 is 60, and its half 30, not 29.99.
const NOMINAL_RATES: [(u32, u32); 14] = [
    (24_000, 1001),
    (24, 1),
    (25, 1),
    (30_000, 1001),
    (30, 1),
    (48, 1),
    (50, 1),
    (60_000, 1001),
    (60, 1),
    (90, 1),
    (100, 1),
    (120, 1),
    (144, 1),
    (240, 1),
];

/// How far an average may be from a standard rate and still be it, in thousandths.
const NOMINAL_TOLERANCE_PERMILLE: u64 = 2;

/// `rate`, or the nearest standard one it averages to.
fn nominal(rate: FrameRate) -> FrameRate {
    let millihertz = rate.millihertz();
    NOMINAL_RATES
        .iter()
        .filter_map(|(numerator, denominator)| FrameRate::new(*numerator, *denominator))
        .filter(|standard| {
            standard.millihertz().abs_diff(millihertz) * 1000
                <= standard.millihertz() * NOMINAL_TOLERANCE_PERMILLE
        })
        .min_by_key(|standard| standard.millihertz().abs_diff(millihertz))
        .unwrap_or(rate)
}

/// The rate `edit` asks for, when it lowers this source's.
pub(super) fn chosen_frame_rate(facts: &MediaFacts, edit: &AttachmentEdit) -> Option<FrameCap> {
    match edit.frame_rate {
        crate::FrameRateChoice::AtMost30 => frame_rate_cap(facts),
        _ => None,
    }
}
