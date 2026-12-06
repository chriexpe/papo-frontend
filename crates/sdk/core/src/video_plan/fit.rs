//! Fit to size: the kept part held to a ceiling. A copy that may already fit is tried first
//! and measured; otherwise a two-pass encode at the bitrate the ceiling leaves, with a lower
//! resolution only by consent, corrected once from the original if it overshoots.

use super::{
    Expected, ExportPlan, ExportRefusal, ExportStep, audio_bps, budget, chosen_frame_rate,
    copy_expected, encodable, kept_us, ladder, proportional_bytes,
};
use crate::{
    AttachmentEdit, EncodeSettings, ExportCapabilities, ExportKind, MAX_ATTACHMENT_BYTES,
    MediaFacts, TrimRange, VideoFacts, VideoRate,
};

/// Fit to size: a copy first when the kept part may already fit, then a two-pass encode under
/// the ceiling (`max_bytes`, held to the attachment limit).
pub(super) fn fit_plan(
    facts: &MediaFacts,
    edit: &AttachmentEdit,
    capabilities: ExportCapabilities,
    (asked, lossless): (Option<TrimRange>, Option<TrimRange>),
    copy_allowed: bool,
    max_bytes: u64,
) -> Result<ExportPlan, ExportRefusal> {
    let max_bytes = max_bytes.min(MAX_ATTACHMENT_BYTES);
    let copy_bytes = proportional_bytes(facts, lossless);
    // The copy is tried first when it may fit; it is measured, never trusted.
    let copy_first = copy_allowed && copy_bytes <= max_bytes;
    let encode = encode_step(facts, edit, capabilities, (asked, max_bytes), false);
    let copy = ExportStep {
        range: lossless,
        kind: ExportKind::Remux,
    };
    match (copy_first, encode) {
        (true, Ok((step, _))) => Ok(ExportPlan {
            steps: vec![copy, step],
            max_bytes,
            compaction: None,
            compacting_steps: 0,
            not_compacted: None,
            expected: copy_expected(lossless, copy_bytes),
        }),
        // The copy may still fit; if it doesn't, the result says it came out too large.
        (true, Err(_)) => Ok(ExportPlan {
            steps: vec![copy],
            max_bytes,
            compaction: None,
            compacting_steps: 0,
            not_compacted: None,
            expected: copy_expected(lossless, copy_bytes),
        }),
        (false, Ok((step, expected))) => Ok(ExportPlan {
            steps: vec![step],
            max_bytes,
            compaction: None,
            compacting_steps: 0,
            not_compacted: None,
            expected,
        }),
        (false, Err(refusal)) => Err(refusal),
    }
}

/// A two-pass encode of `range` under `max_bytes`, and what it is expected to send: at the
/// frame rate `edit` asks for, and at a lower resolution only with the sender's consent
/// (`allow_height`) or when `any_resolution` stands for it (a smaller file, chosen).
pub(super) fn encode_step(
    facts: &MediaFacts,
    edit: &AttachmentEdit,
    capabilities: ExportCapabilities,
    (range, max_bytes): (Option<TrimRange>, u64),
    any_resolution: bool,
) -> Result<(ExportStep, Expected), ExportRefusal> {
    encodable(facts, edit, capabilities)?;
    let video = facts.video.as_ref().ok_or(ExportRefusal::NoVideo)?;
    let kept = kept_us(facts, range);
    let per_track = audio_bps(facts);
    let tracks = u64::try_from(facts.audio.len()).unwrap_or(u64::MAX);
    let audio = u64::from(per_track).saturating_mul(tracks);
    let bps = budget::video_bitrate_bps(max_bytes, kept, audio)
        .filter(|bps| *bps >= budget::MIN_VIDEO_BPS)
        .ok_or(ExportRefusal::TooSmall)?;
    // The resolution the budget carries: the source's own when its bitrate fits (it already
    // looks as it does at that rate), else the ladder's.
    let source_fits = video.bitrate_bps.is_some_and(|source| source <= bps);
    // The resolution at the rate sent: 30 frames a second carry a larger picture than 60.
    let frame_rate = chosen_frame_rate(facts, edit);
    let sent = VideoFacts {
        frame_rate: frame_rate.map(|cap| cap.rate).or(video.frame_rate),
        ..*video
    };
    let feasible = if source_fits {
        video.short_side()
    } else {
        ladder::highest_feasible(&sent, bps).ok_or(ExportRefusal::TooSmall)?
    };
    // Never above the source's own bitrate: a ceiling, not a goal.
    let bps = video.bitrate_bps.map_or(bps, |source| bps.min(source));
    let short_side = if feasible < video.short_side() {
        if !any_resolution && edit.allow_height.is_none_or(|allowed| allowed > feasible) {
            return Err(ExportRefusal::NeedsLowerResolution {
                short_side: feasible,
            });
        }
        Some(feasible)
    } else {
        None
    };
    let settings = EncodeSettings {
        video: VideoRate::TwoPass { bps },
        short_side,
        audio_bps: per_track,
        frame_rate,
    };
    let step = ExportStep {
        range,
        kind: ExportKind::Encode(settings),
    };
    let expected = Expected {
        range,
        bytes: budget::bytes_for(bps.saturating_add(audio), kept).min(max_bytes),
        reencodes: true,
        short_side,
    };
    Ok((step, expected))
}

/// The bitrate for a second encode after `step` came out at `size_bytes` over the plan's
/// ceiling `max_bytes`, `audio_bytes` of them audio; `None` when there is no second try (it is
/// not a two-pass encode, or the corrected bitrate is below the floor).
#[must_use]
pub fn correct(
    step: &ExportStep,
    max_bytes: u64,
    size_bytes: u64,
    audio_bytes: u64,
) -> Option<ExportStep> {
    let ExportKind::Encode(settings) = step.kind else {
        return None;
    };
    let VideoRate::TwoPass { bps } = settings.video else {
        return None;
    };
    let corrected = budget::corrected_bitrate(bps, max_bytes, size_bytes, audio_bytes)?;
    Some(ExportStep {
        range: step.range,
        kind: ExportKind::Encode(EncodeSettings {
            video: VideoRate::TwoPass { bps: corrected },
            ..settings
        }),
    })
}

/// The bytes the audio of a step's encode is expected to take, for [`correct`].
#[must_use]
pub fn audio_bytes(facts: &MediaFacts, step: &ExportStep) -> u64 {
    let ExportKind::Encode(settings) = step.kind else {
        return 0;
    };
    let tracks = u64::try_from(facts.audio.len()).unwrap_or(u64::MAX);
    let bps = u64::from(settings.audio_bps).saturating_mul(tracks);
    budget::bytes_for(bps, kept_us(facts, step.range))
}
