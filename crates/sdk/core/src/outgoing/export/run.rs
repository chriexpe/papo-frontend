//! The blocking half of an export: the exporter's probe, the plan, and its jobs run in order on
//! a private scratch directory, holding scratch space against the profile's budget, until one
//! output fits its ceiling. Staging and verifying that output is `export`'s.

use super::{ExportError, PreparedReport, scratch::ScratchJob};
use crate::outgoing::files::{self, Reference, SourceReservation};
use crate::video_plan::{self, ExportPlan, ExportStep};
use crate::{
    AccountId, AttachmentEdit, ExportFailure, ExportJob, ExportKind, ExportProgress, ExportStop,
    MediaExporter, MediaFacts, TrimGrid,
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
    pub(super) output: PathBuf,
    pub(super) report: PreparedReport,
    _reservation: SourceReservation,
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
    pub(super) reserved: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Inputs {
    /// Probes, plans and runs until an output fits.
    pub(super) fn produce(self) -> Result<Produced, ExportError> {
        files::verify_staged_metadata(&self.root, self.account, self.source)
            .map_err(|_| ExportError::Failed(ExportFailure::Io(std::io::ErrorKind::NotFound)))?;
        let staging = crate::DataRoot::new(&self.root).outgoing_files(self.account);
        let source = files::blob_path(&staging, &self.source.digest);
        let mut reservation = SourceReservation::new(std::sync::Arc::clone(&self.reserved));
        let on_disk = files::oversized_on_disk(&self.root).map_err(io_failure)?;
        let budget = files::MAX_PROFILE_SOURCE_BYTES;
        if !reservation.take(files::EXPORT_ROOM_BYTES, on_disk, budget) {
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
        let facts = self
            .exporter
            .probe(&source, &self.stop)
            .map_err(ExportError::Failed)?;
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
        let report = self.run_steps(&source, &output, &work, &facts, &plan)?;
        Ok(Produced {
            _scratch: scratch,
            output,
            report,
            _reservation: reservation,
        })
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
    ) -> Result<PreparedReport, ExportError> {
        let shares = shares(plan.steps.len());
        let mut last = Err(ExportError::Failed(ExportFailure::OverLimit));
        for (step, (from, to)) in plan.steps.iter().zip(shares) {
            let progress = self.progress.part(from, to);
            last = self.run_step(source, output, work, facts, plan, step, &progress);
            match &last {
                // A copy tried before a size's encode is only an attempt: over its ceiling, or
                // an output that failed its check, the encode from the original follows.
                Err(ExportError::Failed(ExportFailure::OverLimit | ExportFailure::BadOutput)) => {
                    log::debug!("an export step was not kept; trying the next");
                }
                _ => return last,
            }
        }
        last
    }

    fn run_step(
        &self,
        source: &Path,
        output: &Path,
        work: &Path,
        facts: &MediaFacts,
        plan: &ExportPlan,
        step: &ExportStep,
        progress: &ExportProgress,
    ) -> Result<PreparedReport, ExportError> {
        let encode = matches!(step.kind, ExportKind::Encode(_));
        let room = if encode {
            plan.max_bytes + plan.max_bytes / OVERSHOOT_ROOM_DIVISOR
        } else {
            plan.max_bytes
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
                && size <= plan.max_bytes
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
                });
            }
            if !encode {
                break;
            }
            let audio = video_plan::audio_bytes(facts, &current);
            let Some(corrected) = video_plan::correct(&current, plan.max_bytes, size, audio) else {
                break;
            };
            log::debug!("an encode overshot its ceiling; one corrected pass from the original");
            current = corrected;
        }
        remove_output(output)?;
        Err(ExportError::Failed(ExportFailure::OverLimit))
    }
}

/// How the progress ring is shared between steps: a copy is quick next to an encode.
fn shares(steps: usize) -> Vec<(u16, u16)> {
    match steps {
        2 => vec![(0, 150), (150, 1000)],
        _ => vec![(0, 1000)],
    }
}

/// An audio file's trim through the exporter (M4A): a copy cut on its codec frames, which the
/// SDK's own grid says; never a re-encode or a size.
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
    if !matches!(edit.size, crate::SizeChoice::Original) {
        return Err(refused());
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
