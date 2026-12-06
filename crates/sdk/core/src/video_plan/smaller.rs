//! A smaller file (`SizeChoice::Smaller`): the frame rate lowered first, at most 30 a second in
//! the source's own cadence, then the quality, then the resolution as the room needs, all agreed
//! to by choosing it. One constant-quality encode at the source's resolution is tried first,
//! kept under four fifths of the part's bytes (or under the room, for a part over it); a part
//! over the room then gets Fit's two-pass encode at the lowered rate, at whatever resolution
//! the room carries. Audio tracks, colour and HDR are never given up for it: what a re-encode
//! can't keep goes as it would without.

use super::automatic::{why_not, without};
use super::fit::encode_step;
use super::{
    Expected, ExportPlan, ExportRefusal, ExportStep, audio_bps, frame_rate_cap, kept_range,
    proportional_bytes,
};
use crate::{
    AttachmentEdit, EncodeSettings, ExportCapabilities, ExportKind, FrameRateChoice,
    MAX_ATTACHMENT_BYTES, MediaFacts, VideoRate,
};

/// The constant quality a smaller file is tried at: libx264's CRF, a step past Automatic's,
/// with the frames it saves going to the rest.
pub(super) const SMALLER_CRF: u8 = 24;

/// A share of the part a smaller file must save to be kept: one fifth.
const MIN_SAVING_DIVISOR: u64 = 5;

/// The plan of a smaller file held to `max_bytes`.
pub(super) fn plan(
    facts: &MediaFacts,
    edit: &AttachmentEdit,
    capabilities: ExportCapabilities,
    max_bytes: u64,
) -> Result<ExportPlan, ExportRefusal> {
    let max_bytes = max_bytes.min(MAX_ATTACHMENT_BYTES);
    let without = without(facts, edit, capabilities, max_bytes)?;
    if facts.video.is_none() {
        return Ok(without);
    }
    let asked = kept_range(facts, edit.trim)?;
    if let Some(reason) = why_not(facts, edit, capabilities, asked, false) {
        return Ok(ExportPlan {
            not_compacted: Some(reason),
            ..without
        });
    }
    let part_bytes = proportional_bytes(facts, asked);
    let oversized = part_bytes > max_bytes;
    let lowered = AttachmentEdit {
        frame_rate: FrameRateChoice::AtMost30,
        ..*edit
    };
    let mut settings = EncodeSettings::new(
        VideoRate::Quality { crf: SMALLER_CRF },
        None,
        audio_bps(facts),
    );
    if let Some(cap) = frame_rate_cap(facts) {
        settings = settings.at_most(cap);
    }
    let first = ExportStep {
        range: asked,
        kind: ExportKind::Encode(settings),
    };
    let mut steps = vec![first];
    let (ceiling, compacting_steps) = if oversized {
        // Over the room: the fit at the lowered rate follows, at whatever resolution it needs.
        let (fit, _) = encode_step(facts, &lowered, capabilities, (asked, max_bytes), true)?;
        steps.push(fit);
        (max_bytes, 2)
    } else if without.expected.reencodes {
        // An exact cut re-encodes anyway, larger: any compaction under the part beats it.
        steps.extend(without.steps);
        (part_bytes, 1)
    } else {
        steps.extend(without.steps);
        (part_bytes - part_bytes / MIN_SAVING_DIVISOR, 1)
    };
    Ok(ExportPlan {
        steps,
        max_bytes,
        compaction: Some(ceiling.min(max_bytes)),
        compacting_steps,
        not_compacted: None,
        expected: Expected {
            range: asked,
            // A bound, not a prediction: measured once it ran.
            bytes: part_bytes.max(without.expected.bytes).min(max_bytes),
            reencodes: true,
            short_side: None,
        },
    })
}
