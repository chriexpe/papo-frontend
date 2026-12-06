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

pub use automatic::is_large;

mod automatic;
mod budget;
mod ladder;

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
    /// kept as it is. No steps at all also keeps the original.
    pub compaction: Option<u64>,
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
    let copy_allowed = copyable && (edit.cut == TrimCut::Lossless || copy_is_exact);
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
            };
            let encode = ExportStep {
                range: asked,
                kind: ExportKind::Encode(settings),
            };
            Ok(ExportPlan {
                steps: vec![encode],
                max_bytes: MAX_ATTACHMENT_BYTES,
                compaction: None,
                expected: Expected {
                    range: asked,
                    // Of the same order as the source at a visually lossless quality.
                    bytes: proportional_bytes(facts, asked),
                    reencodes: true,
                    short_side: None,
                },
            })
        }
        SizeChoice::Automatic { only_if_large } => {
            automatic::plan(facts, edit, capabilities, asked, only_if_large)
        }
        SizeChoice::FitTo { max_bytes } => fit_plan(
            facts,
            edit,
            capabilities,
            (asked, lossless),
            copy_allowed,
            max_bytes,
        ),
    }
}

/// Fit to size: a copy first when the kept part may already fit, then a two-pass encode under
/// the ceiling (`max_bytes`, held to the attachment limit).
fn fit_plan(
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
    let encode = encode_step(facts, edit, capabilities, asked, max_bytes);
    let copy = ExportStep {
        range: lossless,
        kind: ExportKind::Remux,
    };
    match (copy_first, encode) {
        (true, Ok((step, _))) => Ok(ExportPlan {
            steps: vec![copy, step],
            max_bytes,
            compaction: None,
            expected: copy_expected(lossless, copy_bytes),
        }),
        // The copy may still fit; if it doesn't, the result says it came out too large.
        (true, Err(_)) => Ok(ExportPlan {
            steps: vec![copy],
            max_bytes,
            compaction: None,
            expected: copy_expected(lossless, copy_bytes),
        }),
        (false, Ok((step, expected))) => Ok(ExportPlan {
            steps: vec![step],
            max_bytes,
            compaction: None,
            expected,
        }),
        (false, Err(refusal)) => Err(refusal),
    }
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

/// A two-pass encode of `range` under `max_bytes`, and what it is expected to send.
fn encode_step(
    facts: &MediaFacts,
    edit: &AttachmentEdit,
    capabilities: ExportCapabilities,
    range: Option<TrimRange>,
    max_bytes: u64,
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
    let feasible = if source_fits {
        video.short_side()
    } else {
        ladder::highest_feasible(video, bps).ok_or(ExportRefusal::TooSmall)?
    };
    // Never above the source's own bitrate: a ceiling, not a goal.
    let bps = video.bitrate_bps.map_or(bps, |source| bps.min(source));
    let short_side = if feasible < video.short_side() {
        if edit.allow_height.is_none_or(|allowed| allowed > feasible) {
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

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_automatic;
