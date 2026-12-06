//! Automatic compaction (D7d §5.1): whether a video is large for what it shows, and the plan
//! that compacts it once at a constant quality. The compacted file is kept only when it saves at
//! least a fifth against the part's own bytes; otherwise the part goes as it would without
//! compacting (the original as it is, its lossless cut, or its exact cut). It never lowers the
//! resolution, frame rate or colour, drops audio, or tries again at a lower quality.
//!
//! The thresholds are the plan's starting points; the planner (`super::plan`) owns the rest.

use super::{
    Expected, ExportPlan, ExportRefusal, ExportStep, audio_bps, encodable, kept_range, kept_us,
    proportional_bytes,
};
use crate::{
    AttachmentEdit, EncodeSettings, ExportCapabilities, ExportKind, MAX_ATTACHMENT_BYTES,
    MediaFacts, SizeChoice, TrimRange, VideoCoding, VideoRate,
};

/// The constant quality a compaction encodes at: libx264's CRF, inside the 20–23 the plan
/// calibrated as visually transparent for phone, screen and game captures.
pub(super) const AUTOMATIC_CRF: u8 = 22;

/// A compaction is kept when it saves at least `1 / MIN_SAVING_DIVISOR` of the part's bytes.
const MIN_SAVING_DIVISOR: u64 = 5;

/// When H.264 video is large for what it shows: its shorter side, and the bits per second above
/// which it is, at up to 30 and at 60 frames per second.
const TRIGGERS: [(u32, u64, u64); 5] = [
    (480, 1_500_000, 2_500_000),
    (720, 3_000_000, 5_000_000),
    (1080, 5_000_000, 8_000_000),
    (1440, 8_000_000, 12_000_000),
    (2160, 16_000_000, 24_000_000),
];

/// Frame rates above this many per second take the 60 fps column.
const HIGH_FRAME_RATE: u32 = 40;

/// Whether `range` of the video carries more bits per second than its picture needs: the
/// trigger of the resolution nearest its shorter side, scaled by its picture's area
/// against that resolution's 16:9 one, and raised for codecs that already compress better than
/// H.264 (a re-encode to H.264 would hardly be smaller).
#[must_use]
pub fn is_large(facts: &MediaFacts, range: Option<TrimRange>) -> bool {
    let Some(video) = facts.video.as_ref() else {
        return false;
    };
    let short = video.display_width.min(video.display_height);
    let long = video.display_width.max(video.display_height);
    // The nearest resolution: a 1918 × 1079 picture is 1080p, not 720p.
    let (side, at_30, at_60) = TRIGGERS
        .iter()
        .copied()
        .min_by_key(|(side, _, _)| side.abs_diff(short))
        .unwrap_or(TRIGGERS[0]);
    let fast = video.frame_rate.is_some_and(|rate| {
        rate.denominator > 0
            && u64::from(rate.numerator) > u64::from(HIGH_FRAME_RATE) * u64::from(rate.denominator)
    });
    let trigger = if fast { at_60 } else { at_30 };
    let rung_area = u128::from(side) * u128::from(side) * 16 / 9;
    let area = u128::from(short) * u128::from(long);
    let (raise_num, raise_den) = match video.codec {
        VideoCoding::Hevc | VideoCoding::Vp9 => (3, 2),
        VideoCoding::Av1 => (2, 1),
        _ => (1, 1),
    };
    let threshold = u128::from(trigger) * area * raise_num / (rung_area.max(1) * raise_den);
    u128::from(bits_per_second(facts, range)) > threshold
}

/// The video's bits per second over `range`: its stream's own rate when the container states
/// it, else the whole file's.
fn bits_per_second(facts: &MediaFacts, range: Option<TrimRange>) -> u64 {
    if let Some(bps) = facts.video.as_ref().and_then(|video| video.bitrate_bps) {
        return bps;
    }
    let kept = kept_us(facts, range);
    if kept == 0 {
        return 0;
    }
    let bits = u128::from(proportional_bytes(facts, range)) * 8 * 1_000_000 / u128::from(kept);
    u64::try_from(bits).unwrap_or(u64::MAX)
}

/// The plan of an automatic size: a compaction of the part asked, kept only under its
/// ceiling (`ExportPlan::compaction`), then what the part would be without it. Without a
/// compaction worth trying (no video, one it can't encode faithfully, HDR, or not large while
/// only large ones are) only the latter; with no trim either, the original as it is (no steps).
/// It refuses only what the trim alone would refuse: the size never makes a file fail.
pub(super) fn plan(
    facts: &MediaFacts,
    edit: &AttachmentEdit,
    capabilities: ExportCapabilities,
    only_if_large: bool,
) -> Result<ExportPlan, ExportRefusal> {
    let as_it_is = AttachmentEdit {
        size: SizeChoice::Original,
        ..*edit
    };
    let without = match super::plan(facts, &as_it_is, capabilities) {
        Ok(without) => without,
        Err(ExportRefusal::NothingToDo) => original(facts),
        Err(refusal) => return Err(refusal),
    };
    let Some(video) = facts.video.as_ref() else {
        return Ok(without);
    };
    let asked = kept_range(facts, edit.trim)?;
    // HDR is left alone even at 8 bits: nothing checks its signalling survives an unattended
    // re-encode.
    let worth_trying = encodable(facts, edit, capabilities).is_ok()
        && !video.hdr
        && (!only_if_large || is_large(facts, asked));
    if !worth_trying {
        return Ok(without);
    }
    let part_bytes = proportional_bytes(facts, asked);
    // Against the part's own bytes; an exact cut re-encodes anyway, so a compaction smaller
    // than the part beats its visually lossless fallback.
    let ceiling = if without.expected.reencodes {
        part_bytes
    } else {
        part_bytes - part_bytes / MIN_SAVING_DIVISOR
    };
    let compact = ExportStep {
        range: asked,
        kind: ExportKind::Encode(EncodeSettings {
            video: VideoRate::Quality { crf: AUTOMATIC_CRF },
            short_side: None,
            audio_bps: audio_bps(facts),
        }),
    };
    let mut steps = vec![compact];
    steps.extend(without.steps);
    Ok(ExportPlan {
        steps,
        max_bytes: MAX_ATTACHMENT_BYTES,
        compaction: Some(ceiling),
        expected: Expected {
            range: asked,
            // At most what goes without it: a compaction is measured, never promised.
            bytes: part_bytes.max(without.expected.bytes),
            reencodes: true,
            short_side: None,
        },
    })
}

/// The original sent as it is: no steps.
fn original(facts: &MediaFacts) -> ExportPlan {
    ExportPlan {
        steps: Vec::new(),
        max_bytes: MAX_ATTACHMENT_BYTES,
        compaction: None,
        expected: Expected {
            range: None,
            bytes: facts.size_bytes,
            reencodes: false,
            short_side: None,
        },
    }
}
