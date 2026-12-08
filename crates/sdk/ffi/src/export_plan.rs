//! Export plans and measured preparation reports, with no client-side planner policy.
use crate::{attachment_edit::FfiTrimRange, export_facts::FfiFrameRate};
use papo_sdk_ui::sdk;
/// Typed NotCompacted from the media probe/planner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNotCompacted {
    AlreadyLean,
    CantKeep,
    Unavailable,
    TooLittleSaved,
    Failed,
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
    pub range: Option<FfiTrimRange>,
    pub duration_us: Option<u64>,
    pub reencoded: bool,
    pub short_side: Option<u32>,
    pub source_bytes: u64,
    pub compacted: bool,
    pub not_compacted: Option<FfiNotCompacted>,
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
    TwoPass { bps: u64 },
    Quality { crf: u8 },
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
    pub rate: FfiFrameRate,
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
    pub video: FfiVideoRate,
    pub short_side: Option<u32>,
    pub audio_bps: u32,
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
    Remux,
    Encode { settings: FfiEncodeSettings },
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
    pub range: Option<FfiTrimRange>,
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
    pub range: Option<FfiTrimRange>,
    pub bytes: u64,
    pub reencodes: bool,
    pub short_side: Option<u32>,
}
/// The complete planner result; later steps are alternatives selected by the SDK execution.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiExportPlan {
    pub steps: Vec<FfiExportStep>,
    pub max_bytes: u64,
    pub compaction: Option<u64>,
    pub compacting_steps: u64,
    pub not_compacted: Option<FfiNotCompacted>,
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
