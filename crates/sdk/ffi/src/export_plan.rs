//! Export plans and measured preparation reports, with no client-side planner policy.
use crate::{attachment_edit::FfiTrimRange, export_facts::FfiFrameRate};
use papo_sdk_ui::sdk;
/// Why the SDK kept the permitted original path instead of automatic compaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNotCompacted {
    /// The shared bitrate policy considered the source already small for its content.
    AlreadyLean,
    /// Re-encoding could not preserve source colour, precision or streams.
    CantKeep,
    /// No encoder was available or the tools could not probe the source.
    Unavailable,
    /// The candidate did not save enough bytes to keep.
    TooLittleSaved,
    /// The compaction encode failed and the SDK retained the permitted original path.
    Failed,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::video_plan::NotCompacted> for FfiNotCompacted {
    fn from(value: sdk::video_plan::NotCompacted) -> Self {
        match value {
            sdk::video_plan::NotCompacted::AlreadyLean => Self::AlreadyLean,
            sdk::video_plan::NotCompacted::CantKeep => Self::CantKeep,
            sdk::video_plan::NotCompacted::Unavailable => Self::Unavailable,
            sdk::video_plan::NotCompacted::TooLittleSaved => Self::TooLittleSaved,
            sdk::video_plan::NotCompacted::Failed => Self::Failed,
            _ => Self::Unrecognized,
        }
    }
}
/// The measured result of preparation, distinct from a plan's estimate.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPreparedReport {
    /// Measured interval kept on the original timeline; absent means the whole source.
    pub range: Option<FfiTrimRange>,
    /// Duration read back from the result, in microseconds, when known.
    pub duration_us: Option<u64>,
    /// Whether the video was re-encoded.
    pub reencoded: bool,
    /// Shorter display side in pixels when the resolution was lowered.
    pub short_side: Option<u32>,
    /// Original source length in bytes.
    pub source_bytes: u64,
    /// Whether the result is an accepted automatic compaction.
    pub compacted: bool,
    /// Why automatic compaction was not retained, when applicable.
    pub not_compacted: Option<FfiNotCompacted>,
    /// Actual frame-rate cap applied to re-encoding when it was lowered.
    pub frame_rate: Option<FfiFrameRate>,
}
impl From<sdk::PreparedReport> for FfiPreparedReport {
    fn from(v: sdk::PreparedReport) -> Self {
        Self {
            range: v.range.map(Into::into),
            duration_us: v.duration_us,
            reencoded: v.reencoded,
            short_side: v.short_side,
            source_bytes: v.source_bytes,
            compacted: v.compacted,
            not_compacted: v.not_compacted.map(Into::into),
            frame_rate: v.frame_rate.map(Into::into),
        }
    }
}
/// The SDK's rate-control choice.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiVideoRate {
    /// Two-pass encoding with a target bitrate selected by the SDK budget.
    TwoPass {
        /// Video target bitrate in bits per second.
        bps: u64,
    },
    /// Constant-quality encoding with the selected rate factor.
    Quality {
        /// Constant rate factor passed to the supported video encoder.
        crf: u8,
    },
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::VideoRate> for FfiVideoRate {
    fn from(v: sdk::VideoRate) -> Self {
        match v {
            sdk::VideoRate::TwoPass { bps } => Self::TwoPass { bps },
            sdk::VideoRate::Quality { crf } => Self::Quality { crf },
            _ => Self::Unrecognized,
        }
    }
}
/// A cadence-preserving frame cap.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiFrameCap {
    /// Rational cadence selected by the SDK without duplicating source frames.
    pub rate: FfiFrameRate,
    /// Minimum permitted interval between retained frames, in microseconds.
    pub min_gap_us: u32,
}
impl From<sdk::FrameCap> for FfiFrameCap {
    fn from(v: sdk::FrameCap) -> Self {
        Self {
            rate: v.rate.into(),
            min_gap_us: v.min_gap_us,
        }
    }
}
/// An encode selected by the planner.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiEncodeSettings {
    /// Video rate-control policy chosen by the shared planner.
    pub video: FfiVideoRate,
    /// Requested shorter display side in pixels; absent keeps source resolution.
    pub short_side: Option<u32>,
    /// Audio encoder bitrate in bits per second.
    pub audio_bps: u32,
    /// Cadence-preserving frame cap; absent keeps the source rate.
    pub frame_rate: Option<FfiFrameCap>,
}
impl From<sdk::EncodeSettings> for FfiEncodeSettings {
    fn from(v: sdk::EncodeSettings) -> Self {
        Self {
            video: v.video.into(),
            short_side: v.short_side,
            audio_bps: v.audio_bps,
            frame_rate: v.frame_rate.map(Into::into),
        }
    }
}
/// One export job's kind.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiExportKind {
    /// Copy encoded streams into the output container without re-encoding.
    Remux,
    /// Re-encode once with the shared planner settings.
    Encode {
        /// The exact encode settings selected by the SDK.
        settings: FfiEncodeSettings,
    },
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::ExportKind> for FfiExportKind {
    fn from(v: sdk::ExportKind) -> Self {
        match v {
            sdk::ExportKind::Remux => Self::Remux,
            sdk::ExportKind::Encode(settings) => Self::Encode {
                settings: settings.into(),
            },
            _ => Self::Unrecognized,
        }
    }
}
/// One ordered SDK export step.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiExportStep {
    /// Interval to keep on the original timeline; absent keeps the whole source.
    pub range: Option<FfiTrimRange>,
    /// Whether the step copies or re-encodes the retained media.
    pub kind: FfiExportKind,
}
impl From<sdk::video_plan::ExportStep> for FfiExportStep {
    fn from(v: sdk::video_plan::ExportStep) -> Self {
        Self {
            range: v.range.map(Into::into),
            kind: v.kind.into(),
        }
    }
}
/// The estimate presented before tools run.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiExportExpected {
    /// Expected effective interval, including any preceding keyframe for a lossless cut.
    pub range: Option<FfiTrimRange>,
    /// Estimated encoded result length in bytes; the prepared report is measured later.
    pub bytes: u64,
    /// Whether the first planned step re-encodes video.
    pub reencodes: bool,
    /// Expected shorter display side in pixels when lower than the source.
    pub short_side: Option<u32>,
}
/// The complete planner result; later steps are alternatives selected by the SDK execution.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiExportPlan {
    /// Ordered candidate jobs; later jobs run only when the SDK execution policy requires them.
    pub steps: Vec<FfiExportStep>,
    /// Byte ceiling applied to every accepted result.
    pub max_bytes: u64,
    /// Maximum bytes for keeping an automatic compaction; a larger candidate falls back under
    /// SDK policy.
    pub compaction: Option<u64>,
    /// Number of leading steps that attempt to make the video smaller.
    pub compacting_steps: u64,
    /// Reason automatic compaction will not be attempted, when applicable.
    pub not_compacted: Option<FfiNotCompacted>,
    /// Estimate to show before native tools run.
    pub expected: FfiExportExpected,
}
impl From<sdk::video_plan::ExportPlan> for FfiExportPlan {
    fn from(v: sdk::video_plan::ExportPlan) -> Self {
        Self {
            steps: v.steps.into_iter().map(Into::into).collect(),
            max_bytes: v.max_bytes,
            compaction: v.compaction,
            compacting_steps: v.compacting_steps as u64,
            not_compacted: v.not_compacted.map(Into::into),
            expected: FfiExportExpected {
                range: v.expected.range.map(Into::into),
                bytes: v.expected.bytes,
                reencodes: v.expected.reencodes,
                short_side: v.expected.short_side,
            },
        }
    }
}
