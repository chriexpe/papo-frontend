//! The blocking half of an export: the exporter's probe, the plan, and its jobs run in order on
//! a private scratch directory, holding scratch space against the profile's budget, until one
//! output fits its ceiling. Staging and verifying that output is `export`'s.

use super::{ExportError, PreparedReport, scratch::ScratchJob};
use crate::outgoing::files::{self, Reference, SourceReservation};
use crate::video_plan::{self, ExportPlan, ExportStep, NotCompacted};
use crate::{
    AccountId, AttachmentEdit, EncodeSettings, ExportFailure, ExportJob, ExportKind,
    ExportProgress, ExportStop, MediaExporter, MediaFacts, TrimGrid, VideoRate,
};
use std::path::{Path, PathBuf};

/// An encode may run this far past its ceiling (a quarter, within the scratch room the source
/// budget keeps free) before it is stopped, so an overshoot is measured for its correction
/// rather than cut off at the limit.
const OVERSHOOT_ROOM_DIVISOR: u64 = 4;

/// A finished job's output, still in its scratch directory.
pub(super) struct Produced {
    /// Removed, with the output, once the output is staged.
    _scratch: ScratchJob,
    /// The file written; `None` when the original is sent as it is.
    pub(super) output: Option<PathBuf>,
    pub(super) report: PreparedReport,
    _reservation: SourceReservation,
}

impl Produced {
    /// What `ran` came to: `output` to stage, or the original as it is.
    fn of(
        scratch: ScratchJob,
        output: Option<PathBuf>,
        ran: Ran,
        reservation: SourceReservation,
    ) -> Self {
        let (output, report) = match ran {
            Ran::Output(report) => (output, report),
            Ran::Original(report) => (None, report),
        };
        Self {
            _scratch: scratch,
            output,
            report,
            _reservation: reservation,
        }
    }
}

/// What a blocking export needs.
pub(super) struct Inputs {
    pub(super) exporter: std::sync::Arc<dyn MediaExporter>,
    pub(super) root: PathBuf,
    pub(super) account: AccountId,
    pub(super) source: Reference,
    pub(super) edit: AttachmentEdit,
    /// An audio file's own trim grid, read by the SDK; `None` for video.
    pub(super) grid: Option<TrimGrid>,
    pub(super) stop: ExportStop,
    pub(super) progress: ExportProgress,
    pub(super) reserved: std::sync::Arc<std::sync::Mutex<u64>>,
    pub(super) staging_budget: u64,
}

impl Inputs {
    /// Probes, plans and runs until an output fits.
    pub(super) fn produce(self) -> Result<Produced, ExportError> {
        files::verify_staged_metadata(&self.root, self.account, self.source)
            .map_err(|_| ExportError::Failed(ExportFailure::Io(std::io::ErrorKind::NotFound)))?;
        let staging = crate::DataRoot::new(&self.root).outgoing_files(self.account);
        let source = files::blob_path(&staging, &self.source.digest);
        let mut reservation = SourceReservation::new(std::sync::Arc::clone(&self.reserved));
        if !reservation
            .take(
                &self.root,
                files::EXPORT_ROOM_BYTES,
                self.staging_budget,
                files::EXPORT_ROOM_BYTES,
            )
            .map_err(io_failure)?
        {
            return Err(ExportError::Failed(ExportFailure::Io(
                std::io::ErrorKind::StorageFull,
            )));
        }
        let scratch = ScratchJob::create(&self.root, self.account)
            .map_err(|_| ExportError::Failed(ExportFailure::Io(std::io::ErrorKind::Other)))?;
        if self.stop.is_stopped() {
            return Err(ExportError::Failed(ExportFailure::Stopped));
        }
        let capabilities = self.exporter.capabilities();
        let facts = match self.exporter.probe(&source, &self.stop) {
            Ok(facts) => facts,
            // An automatic size alone never makes a file fail: unread by the tools (none here,
            // or a file they don't take), it goes as it is.
            Err(failure)
                if failure != ExportFailure::Stopped
                    && self.edit.trim.is_none()
                    && matches!(
                        self.edit.size,
                        crate::SizeChoice::Automatic { .. } | crate::SizeChoice::Smaller { .. }
                    ) =>
            {
                log::debug!("a source the tools didn't read ({failure:?}) goes as it is");
                let max_bytes = match self.edit.size {
                    crate::SizeChoice::Automatic { max_bytes, .. }
                    | crate::SizeChoice::Smaller { max_bytes } => max_bytes,
                    _ => crate::MAX_ATTACHMENT_BYTES,
                };
                let ran = as_it_is(self.source.size_bytes, None, max_bytes)?
                    .because(Some(NotCompacted::Unavailable));
                return Ok(Produced::of(scratch, None, ran, reservation));
            }
            Err(failure) => return Err(ExportError::Failed(failure)),
        };
        let plan = match self.grid {
            Some(grid) => audio_plan(&facts, &self.edit, grid, capabilities)?,
            None => {
                video_plan::plan(&facts, &self.edit, capabilities).map_err(ExportError::Refused)?
            }
        };
        let work = scratch
            .work()
            .map_err(|_| ExportError::Failed(ExportFailure::Io(std::io::ErrorKind::Other)))?;
        let output = scratch.output();
        let ran = self.run_steps(&source, &output, &work, &facts, &plan)?;
        Ok(Produced::of(scratch, Some(output), ran, reservation))
    }

    /// Runs the plan's steps: a copy that fits ends it; an encode over the ceiling is corrected
    /// once, from the original.
    fn run_steps(
        &self,
        source: &Path,
        output: &Path,
        work: &Path,
        facts: &MediaFacts,
        plan: &ExportPlan,
    ) -> Result<Ran, ExportError> {
        let mut last = Err(ExportError::Failed(ExportFailure::OverLimit));
        // Why an automatic size goes without compacting: the plan's, or what its attempt met.
        let mut not_compacted = plan.not_compacted;
        for (index, (step, (from, to))) in plan.steps.iter().zip(shares(plan)).enumerate() {
            let progress = self.progress.part(from, to);
            let compacting = index < plan.compacting_steps;
            let ceiling = match plan.compaction {
                Some(ceiling) if index == 0 => ceiling.min(plan.max_bytes),
                _ => plan.max_bytes,
            };
            last = self.run_step(source, output, work, facts, step, ceiling, &progress);
            match &last {
                Ok(_) => {
                    return last.map(|report| {
                        Ran::Output(PreparedReport {
                            compacted: compacting,
                            not_compacted: (!compacting).then_some(not_compacted).flatten(),
                            ..report
                        })
                    });
                }
                // A compaction is only an attempt: whatever stops it but a stop, the part goes
                // as it would without one.
                Err(ExportError::Failed(failure))
                    if compacting && *failure != ExportFailure::Stopped =>
                {
                    log::debug!("a compaction was not kept ({failure:?}); sending without it");
                    not_compacted = Some(match failure {
                        ExportFailure::OverLimit => NotCompacted::TooLittleSaved,
                        _ => NotCompacted::Failed,
                    });
                }
                // So is a copy tried before a size's encode: over its ceiling, or an output that
                // failed its check, the encode from the original follows.
                Err(ExportError::Failed(ExportFailure::OverLimit | ExportFailure::BadOutput)) => {
                    log::debug!("an export step was not kept; trying the next");
                }
                Err(_) => return last.map(Ran::Output),
            }
        }
        // Nothing to run, or only compactions that were not kept: the original as it is.
        if plan.steps.len() == plan.compacting_steps {
            return match as_it_is(facts.size_bytes, Some(facts.duration_us), plan.max_bytes) {
                Ok(ran) => Ok(ran.because(not_compacted)),
                // Nothing to fall back to: what stopped the attempt is the answer (a full disk
                // or a timeout is tried again; only a real overshoot is over the limit).
                Err(over) => match last {
                    Err(ExportError::Failed(ExportFailure::OverLimit)) | Ok(_) => Err(over),
                    Err(failure) => Err(failure),
                },
            };
        }
        last.map(Ran::Output)
    }

    fn run_step(
        &self,
        source: &Path,
        output: &Path,
        work: &Path,
        facts: &MediaFacts,
        step: &ExportStep,
        max_bytes: u64,
        progress: &ExportProgress,
    ) -> Result<PreparedReport, ExportError> {
        let encode = matches!(step.kind, ExportKind::Encode(_));
        // A two-pass encode may overshoot for its correction to measure; anything else stops
        // at its ceiling (a compaction past it is already not worth keeping).
        let correctable = matches!(
            step.kind,
            ExportKind::Encode(EncodeSettings {
                video: VideoRate::TwoPass { .. },
                ..
            })
        );
        let room = if correctable {
            max_bytes + max_bytes / OVERSHOOT_ROOM_DIVISOR
        } else {
            max_bytes
        };
        let mut current = *step;
        // One correction at most, always from the original.
        for attempt in 0..2 {
            remove_output(output)?;
            let job = ExportJob {
                source,
                output,
                scratch: work,
                range: current.range,
                kind: current.kind,
                max_bytes: room,
            };
            let attempt_progress = if attempt == 0 {
                progress.clone()
            } else {
                progress.part(500, 1000)
            };
            let exported = match self.exporter.export(&job, &self.stop, &attempt_progress) {
                Ok(exported) => Some(exported),
                Err(ExportFailure::OverLimit) if encode => None,
                Err(failure) => return Err(ExportError::Failed(failure)),
            };
            let size = match exported {
                Some(_) => std::fs::metadata(output).map_err(io_failure)?.len(),
                // Stopped at the room: at least that large.
                None => room.saturating_add(1),
            };
            if let Some(exported) = exported
                && size <= max_bytes
            {
                return Ok(PreparedReport {
                    // What the file really holds, measured: a lossless cut's edges.
                    range: current.range.map(|_| exported.kept(current.range)),
                    duration_us: Some(exported.duration_us),
                    reencoded: encode,
                    short_side: match current.kind {
                        ExportKind::Encode(settings) => settings.short_side,
                        ExportKind::Remux => None,
                    },
                    source_bytes: facts.size_bytes,
                    compacted: false,
                    not_compacted: None,
                    frame_rate: match current.kind {
                        ExportKind::Encode(settings) => settings.frame_rate.map(|cap| cap.rate),
                        ExportKind::Remux => None,
                    },
                });
            }
            if !encode {
                break;
            }
            let audio = video_plan::audio_bytes(facts, &current);
            let Some(corrected) = video_plan::correct(&current, max_bytes, size, audio) else {
                break;
            };
            log::debug!("an encode overshot its ceiling; one corrected pass from the original");
            current = corrected;
        }
        remove_output(output)?;
        Err(ExportError::Failed(ExportFailure::OverLimit))
    }
}

/// How the progress ring is shared between a plan's steps, in thousandths: a copy is quick
/// next to an encode, so it gets a sixth of an encode's share.
fn shares(plan: &ExportPlan) -> Vec<(u16, u16)> {
    let weight = |step: &ExportStep| match step.kind {
        ExportKind::Remux => 1_u32,
        _ => 6,
    };
    let total: u32 = plan.steps.iter().map(weight).sum::<u32>().max(1);
    let mut from = 0_u32;
    plan.steps
        .iter()
        .map(|step| {
            let to = from + weight(step);
            let share = |at: u32| u16::try_from(at * 1000 / total).unwrap_or(1000);
            let part = (share(from), share(to));
            from = to;
            part
        })
        .collect()
}

impl Ran {
    /// This, an automatic size not compacting it for `reason`.
    const fn because(self, reason: Option<NotCompacted>) -> Self {
        match self {
            Self::Output(report) => Self::Output(PreparedReport {
                not_compacted: reason,
                ..report
            }),
            Self::Original(report) => Self::Original(PreparedReport {
                not_compacted: reason,
                ..report
            }),
        }
    }
}

/// What running a plan came to.
#[derive(Clone, Copy)]
pub(super) enum Ran {
    /// An output, in scratch, and what it holds.
    Output(PreparedReport),
    /// Nothing written: the original is sent as it is (an automatic size with no trim that
    /// found nothing worth compacting).
    Original(PreparedReport),
}

/// The original kept as it is, when it fits `max_bytes`: an oversized source can only go
/// trimmed or fitted, and no automatic size makes it fit by itself.
fn as_it_is(size_bytes: u64, duration_us: Option<u64>, max_bytes: u64) -> Result<Ran, ExportError> {
    if size_bytes > max_bytes.min(crate::MAX_ATTACHMENT_BYTES) {
        return Err(ExportError::Failed(ExportFailure::OverLimit));
    }
    Ok(Ran::Original(PreparedReport {
        range: None,
        duration_us,
        reencoded: false,
        short_side: None,
        source_bytes: size_bytes,
        compacted: false,
        not_compacted: None,
        frame_rate: None,
    }))
}

/// An audio file's trim through the exporter (M4A): a copy cut on its codec frames, which the
/// SDK's own grid says; never a re-encode or a size (an automatic one leaves it as it is).
fn audio_plan(
    facts: &MediaFacts,
    edit: &AttachmentEdit,
    grid: TrimGrid,
    capabilities: crate::ExportCapabilities,
) -> Result<ExportPlan, ExportError> {
    if !capabilities.remux {
        return Err(ExportError::Refused(video_plan::ExportRefusal::NoTools));
    }
    let refused = || ExportError::Refused(video_plan::ExportRefusal::NothingToDo);
    // Audio is never compacted: an automatic size leaves it as it is, or only trimmed.
    match (edit.size, edit.trim) {
        (crate::SizeChoice::Automatic { .. } | crate::SizeChoice::Smaller { .. }, None) => {
            return Ok(ExportPlan {
                steps: Vec::new(),
                max_bytes: crate::MAX_ATTACHMENT_BYTES,
                compaction: None,
                compacting_steps: 0,
                not_compacted: None,
                expected: video_plan::Expected {
                    range: None,
                    bytes: facts.size_bytes,
                    reencodes: false,
                    short_side: None,
                },
            });
        }
        (
            crate::SizeChoice::Original
            | crate::SizeChoice::Automatic { .. }
            | crate::SizeChoice::Smaller { .. },
            _,
        ) => {}
        _ => return Err(refused()),
    }
    let asked = edit.trim.ok_or_else(refused)?;
    let range = grid.snap(asked).ok_or(ExportError::Refused(
        video_plan::ExportRefusal::RangeTooShort,
    ))?;
    Ok(video_plan::audio_copy(facts, range))
}

fn remove_output(output: &Path) -> Result<(), ExportError> {
    match std::fs::remove_file(output) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_failure(error)),
    }
}

#[expect(clippy::needless_pass_by_value, reason = "used as a map_err function")]
fn io_failure(error: std::io::Error) -> ExportError {
    ExportError::Failed(ExportFailure::Io(error.kind()))
}
