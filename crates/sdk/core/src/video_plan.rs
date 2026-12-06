//! Planning a video's export from what its probe read and what the sender chose: where the cut
//! really lands, whether the streams are copied or re-encoded, at what bitrate and resolution,
//! and what the result is expected to weigh. Pure: no I/O, no clock, typed refusals only. Shared
//! by every client, so an editor shows the same estimate the SDK then runs.
//!
//! Owns the policy: a lossless cut starts at the keyframe at or before the requested start and
//! ends where asked; an exact cut, or a size the copy cannot meet, re-encodes the kept part once
//! (trimming and resizing in the same encode); a size is a ceiling, never a goal (a copy that
//! fits is used as it is, and an encode never pads); a lower resolution needs the sender's
//! consent; frame rate, audio streams and colour are never changed, and a source a re-encode
//! cannot keep (more than 8 bits, chroma other than 4:2:0, subtitle or data streams while not
//! anonymizing) is refused for re-encoding rather than altered. Leaves running the plan, and
//! correcting an encode that came out large ([`correct`]), to `outgoing::export`.
//!
//! The budget arithmetic and the resolution ladder are ported from `DeepShrink` (`budget`,
//! `ladder`; MIT, see their headers).

pub use automatic::{NotCompacted, is_large};
pub use fit::{audio_bytes, correct};
use frame_rate::chosen_frame_rate;
pub use frame_rate::frame_rate_cap;

mod automatic;
mod budget;
mod fit;
mod frame_rate;
mod ladder;
mod smaller;

use crate::{
    AttachmentEdit, EncodeSettings, ExportCapabilities, ExportKind, MAX_ATTACHMENT_BYTES,
    MediaFacts, ProbedContainer, SizeChoice, TrimCut, TrimRange, VideoRate,
};

/// The constant rate factor of an exact cut kept at its original size: visually lossless for
/// H.264, since nothing asked for a smaller file.
/// How late a source's first keyframe may come and still count as its start, in microseconds:
/// a stream's B-frame delay. Later, its shown part begins on a frame a copy can't start from.
const FIRST_KEYFRAME_SLACK_US: u64 = 250_000;

const EXACT_CUT_CRF: u8 = 18;

/// The shortest part an export keeps, in microseconds.
const MIN_KEPT_US: u64 = 100_000;

/// How a sender's choice for a video will be exported.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExportPlan {
    /// The jobs, in order: a copy first when one may already fit, then the re-encode run only
    /// if the copy came out over the ceiling.
    pub steps: Vec<ExportStep>,
    /// The ceiling every result is held to, in bytes.
    pub max_bytes: u64,
    /// An automatic size: the first step only compacts, and is kept when it comes to at most
    /// this many bytes; past them it gives way to the rest, and with no rest the original is
    /// kept as it is (when it fits `max_bytes`). No steps at all also keeps the original.
    pub compaction: Option<u64>,
    /// How many of the first steps make the video smaller (an automatic size's compaction, and
    /// for a smaller file its fit); the rest send it as it would go without.
    pub compacting_steps: usize,
    /// Why an automatic size won't compact this video, when it won't even try.
    pub not_compacted: Option<NotCompacted>,
    /// What a client shows before anything runs: the first step's range and size.
    pub expected: Expected,
}

/// One job of a plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExportStep {
    /// The part kept on the source's timeline; `None` keeps all of it.
    pub range: Option<TrimRange>,
    /// Copy or re-encode.
    pub kind: ExportKind,
}

/// What a plan is expected to send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Expected {
    /// The part sent: the lossless cut's start on its keyframe, or exactly the range asked.
    pub range: Option<TrimRange>,
    /// About how many bytes it will be, in proportion for a copy and from the budget for a
    /// re-encode. Measured only once the export ran.
    pub bytes: u64,
    /// It re-encodes the video.
    pub reencodes: bool,
    /// The shorter side it is sent at, when lower than the source's.
    pub short_side: Option<u32>,
}

/// Why a choice can't be exported as it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExportRefusal {
    /// The edit neither trims nor resizes.
    #[error("nothing to export")]
    NothingToDo,
    /// The source has no video stream.
    #[error("no video")]
    NoVideo,
    /// The range keeps nothing, or less than a tenth of a second.
    #[error("range too short")]
    RangeTooShort,
    /// No media tools on this device.
    #[error("no media tools")]
    NoTools,
    /// It needs a re-encode and this device has no encoder.
    #[error("no encoder")]
    NoEncoder,
    /// Its container can't be copied (only re-encoded): ask for an exact cut or a size.
    #[error("container cannot be copied")]
    CannotCopy,
    /// It needs a re-encode and its pixels have more than 8 bits (HDR10, 10-bit): re-encoding
    /// would turn it into 8-bit, so it is refused.
    #[error("more than 8 bits")]
    HighBitDepth,
    /// It needs a re-encode and its chroma isn't 4:2:0: re-encoding would change its colour.
    #[error("chroma not 4:2:0")]
    Chroma,
    /// It needs a re-encode and it has subtitle or data streams an MP4 re-encode can't carry
    /// (anonymizing removes them anyway).
    #[error("streams a re-encode drops")]
    ExtraStreams,
    /// The size can be met only with a shorter side of `short_side` pixels: the sender's
    /// consent ([`AttachmentEdit::allow_height`]) is needed.
    #[error("needs a lower resolution")]
    NeedsLowerResolution {
        /// The highest shorter side that fits, in pixels.
        short_side: u32,
    },
    /// The size can't hold this length of video at any resolution: trim it, or allow more.
    #[error("size too small for the length")]
    TooSmall,
}

/// Plans `edit` on a source of `facts`, with what this device's exporter can do.
///
/// # Errors
/// The [`ExportRefusal`] that stops it.
pub fn plan(
    facts: &MediaFacts,
    edit: &AttachmentEdit,
    capabilities: ExportCapabilities,
) -> Result<ExportPlan, ExportRefusal> {
    if !edit.exports() {
        return Err(ExportRefusal::NothingToDo);
    }
    // Before the video and tools are required: an automatic size never refuses a file.
    match edit.size {
        SizeChoice::Automatic {
            only_if_large,
            max_bytes,
        } => return automatic::plan(facts, edit, capabilities, only_if_large, max_bytes),
        SizeChoice::Smaller { max_bytes } => {
            return smaller::plan(facts, edit, capabilities, max_bytes);
        }
        _ => {}
    }
    if facts.video.is_none() {
        return Err(ExportRefusal::NoVideo);
    }
    if !capabilities.remux {
        return Err(ExportRefusal::NoTools);
    }
    let asked = kept_range(facts, edit.trim)?;
    let snapped = asked.map(|range| snap_to_keyframe(range, &facts.keyframes_us));
    // A copy needs a keyframe at or before its start; a source whose shown part begins past
    // its first keyframe (an earlier lossless cut hiding a pre-roll) has none at its start.
    let starts_on_keyframe = facts
        .keyframes_us
        .first()
        .is_none_or(|first| *first <= FIRST_KEYFRAME_SLACK_US);
    let copyable = starts_on_keyframe
        && snapped.is_none_or(|snapped| snapped.is_some())
        && matches!(
            facts.container,
            ProbedContainer::Mp4 | ProbedContainer::Matroska
        );
    let lossless = snapped.flatten().or(asked);
    // A lossless cut that lands where asked is already exact.
    let copy_is_exact = lossless == asked;
    // A copy keeps every frame: fewer asked for, only an encode gives them.
    let copy_allowed = copyable
        && chosen_frame_rate(facts, edit).is_none()
        && (edit.cut == TrimCut::Lossless || copy_is_exact);
    match edit.size {
        SizeChoice::Original => {
            if copy_allowed {
                let step = ExportStep {
                    range: lossless,
                    kind: ExportKind::Remux,
                };
                return Ok(ExportPlan {
                    steps: vec![step],
                    max_bytes: MAX_ATTACHMENT_BYTES,
                    compaction: None,
                    compacting_steps: 0,
                    not_compacted: None,
                    expected: Expected {
                        range: lossless,
                        bytes: proportional_bytes(facts, lossless),
                        reencodes: false,
                        short_side: None,
                    },
                });
            }
            if edit.cut == TrimCut::Lossless {
                return Err(ExportRefusal::CannotCopy);
            }
            encodable(facts, edit, capabilities)?;
            let settings = EncodeSettings {
                video: VideoRate::Quality { crf: EXACT_CUT_CRF },
                short_side: None,
                audio_bps: audio_bps(facts),
                frame_rate: chosen_frame_rate(facts, edit),
            };
            let encode = ExportStep {
                range: asked,
                kind: ExportKind::Encode(settings),
            };
            Ok(ExportPlan {
                steps: vec![encode],
                max_bytes: MAX_ATTACHMENT_BYTES,
                compaction: None,
                compacting_steps: 0,
                not_compacted: None,
                expected: Expected {
                    range: asked,
                    // Of the same order as the source at a visually lossless quality.
                    bytes: proportional_bytes(facts, asked),
                    reencodes: true,
                    short_side: None,
                },
            })
        }
        // Planned above, before the video and tools are required.
        SizeChoice::Automatic { .. } | SizeChoice::Smaller { .. } => {
            Err(ExportRefusal::NothingToDo)
        }
        SizeChoice::FitTo { max_bytes } => fit::fit_plan(
            facts,
            edit,
            capabilities,
            (asked, lossless),
            copy_allowed,
            max_bytes,
        ),
    }
}

/// The plan of an audio file's trim through the exporter: a copy of `range`, already snapped to
/// its codec frames by the SDK's own grid.
#[must_use]
pub fn audio_copy(facts: &MediaFacts, range: TrimRange) -> ExportPlan {
    let range = Some(range);
    ExportPlan {
        steps: vec![ExportStep {
            range,
            kind: ExportKind::Remux,
        }],
        max_bytes: MAX_ATTACHMENT_BYTES,
        compaction: None,
        compacting_steps: 0,
        not_compacted: None,
        expected: copy_expected(range, proportional_bytes(facts, range)),
    }
}

fn copy_expected(range: Option<TrimRange>, bytes: u64) -> Expected {
    Expected {
        range,
        bytes,
        reencodes: false,
        short_side: None,
    }
}

/// Refuses a re-encode this source can't take without a change nobody asked for.
fn encodable(
    facts: &MediaFacts,
    edit: &AttachmentEdit,
    capabilities: ExportCapabilities,
) -> Result<(), ExportRefusal> {
    let video = facts.video.as_ref().ok_or(ExportRefusal::NoVideo)?;
    if !capabilities.encode {
        return Err(ExportRefusal::NoEncoder);
    }
    if video.bit_depth > 8 {
        return Err(ExportRefusal::HighBitDepth);
    }
    if video.chroma != crate::Chroma::Yuv420 {
        return Err(ExportRefusal::Chroma);
    }
    if facts.other_streams > 0 && !edit.anonymize.is_on() {
        return Err(ExportRefusal::ExtraStreams);
    }
    Ok(())
}

/// The AAC bitrate for each audio stream of a re-encode: the source's own, within 64–160 kbit/s
/// for mono and stereo and 128–320 kbit/s for more channels, in steps of 16 kbit/s.
fn audio_bps(facts: &MediaFacts) -> u32 {
    let mut most = 0;
    for track in &facts.audio {
        let (low, high) = if track.channels > 2 {
            (128_000, 320_000)
        } else {
            (64_000, 160_000)
        };
        let source = track.bitrate_bps.unwrap_or(128_000);
        let bps = source.clamp(low, high) / 16_000 * 16_000;
        most = most.max(u32::try_from(bps).unwrap_or(u32::MAX));
    }
    most
}

/// The range asked, clamped to the source; `None` for all of it.
fn kept_range(
    facts: &MediaFacts,
    trim: Option<TrimRange>,
) -> Result<Option<TrimRange>, ExportRefusal> {
    let Some(range) = trim else {
        return Ok(None);
    };
    let end_us = range.end_us.min(facts.duration_us);
    if end_us <= range.start_us || end_us - range.start_us < MIN_KEPT_US {
        return Err(ExportRefusal::RangeTooShort);
    }
    if range.start_us == 0 && end_us == facts.duration_us {
        return Ok(None);
    }
    Ok(Some(TrimRange {
        start_us: range.start_us,
        end_us,
    }))
}

/// `range` with its start moved back to the keyframe at or before it; its end stays. The
/// file's start when no keyframes are known, or when the first comes within
/// [`FIRST_KEYFRAME_SLACK_US`] of it (a B-frame delay); `None` when none comes before the start.
fn snap_to_keyframe(range: TrimRange, keyframes_us: &[u64]) -> Option<TrimRange> {
    let at = keyframes_us.partition_point(|keyframe| *keyframe <= range.start_us);
    let start_us = match at.checked_sub(1) {
        Some(index) => keyframes_us[index],
        None if keyframes_us
            .first()
            .is_none_or(|first| *first <= FIRST_KEYFRAME_SLACK_US) =>
        {
            0
        }
        None => return None,
    };
    Some(TrimRange {
        start_us,
        end_us: range.end_us,
    })
}

fn kept_us(facts: &MediaFacts, range: Option<TrimRange>) -> u64 {
    range.map_or(facts.duration_us, |range| range.end_us - range.start_us)
}

/// A copy's size in proportion to the part kept.
fn proportional_bytes(facts: &MediaFacts, range: Option<TrimRange>) -> u64 {
    if facts.duration_us == 0 {
        return facts.size_bytes;
    }
    let bytes = u128::from(facts.size_bytes) * u128::from(kept_us(facts, range))
        / u128::from(facts.duration_us);
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

/// The bytes the part `trim` keeps of the source, in proportion to its length: what an
/// automatic size measures its saving against.
#[must_use]
pub fn part_bytes(facts: &MediaFacts, trim: Option<TrimRange>) -> u64 {
    proportional_bytes(facts, trim)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_automatic;
