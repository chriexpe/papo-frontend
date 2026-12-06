//! The SDK's exporter port (`papo_sdk::MediaExporter`) over `FFmpeg` (`ffmpeg`): found and
//! checked once, on first use, off the interface thread; each job runs on the SDK's blocking
//! worker, one export at a time per client (the SDK's slot). The last source probed is kept for
//! that source's jobs, which need its stream layout.

use crate::ffmpeg::{self, Tools};
use papo_sdk::{
    ExportCapabilities, ExportFailure, ExportJob, ExportProgress, ExportStop, ExportedFile,
    MediaExporter, MediaFacts,
};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// What the tool check found.
#[derive(Clone)]
enum Found {
    /// Not checked yet, or its last check timed out: asked again on next use rather than
    /// leaving video editing off.
    Unknown,
    /// No tools that run.
    Missing,
    /// Tools that run, and what they do.
    Tools(Tools),
}

/// The tools found here, kept for the process once a check has said.
static TOOLS: Mutex<Found> = Mutex::new(Found::Unknown);

/// The tools, checked on first use. Blocking then (it runs them): call it off the UI thread.
fn tools() -> Option<Tools> {
    let mut found = TOOLS.lock().unwrap_or_else(PoisonError::into_inner);
    if matches!(*found, Found::Unknown) {
        let Ok(checked) = Tools::find() else {
            log::info!("a media tool check timed out; it is asked again on next use");
            return None;
        };
        *found = checked.map_or(Found::Missing, Found::Tools);
    }
    match &*found {
        Found::Tools(tools) => Some(tools.clone()),
        Found::Unknown | Found::Missing => None,
    }
}

/// Whether video can be trimmed or fitted here at all: an oversized video is admitted only
/// then. Blocking the first time (it runs the tools): call it off the UI thread.
pub(crate) fn can_copy() -> bool {
    tools().is_some()
}

/// `FFmpeg` as the SDK's exporter.
#[derive(Default)]
pub(crate) struct FfmpegExporter {
    last: Mutex<Option<(PathBuf, ffmpeg::jobs::Probe)>>,
}

impl FfmpegExporter {
    /// The source's probe: the one kept when it is the same file, else a new one.
    fn probed(
        &self,
        source: &Path,
        stop: &ExportStop,
    ) -> Result<ffmpeg::jobs::Probe, ExportFailure> {
        let kept = self
            .last
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|(path, _)| path == source)
            .map(|(_, probe)| probe.clone());
        if let Some(probe) = kept {
            return Ok(probe);
        }
        let tools = tools().ok_or(ExportFailure::Unavailable)?;
        let stopped = || stop.is_stopped();
        let probe = ffmpeg::probe(&tools, source, &stopped)?;
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((source.to_path_buf(), probe.clone()));
        Ok(probe)
    }
}

impl MediaExporter for FfmpegExporter {
    fn capabilities(&self) -> ExportCapabilities {
        tools().map_or_else(ExportCapabilities::default, |tools| {
            ExportCapabilities::new(true, tools.encode)
        })
    }

    fn probe(&self, source: &Path, stop: &ExportStop) -> Result<MediaFacts, ExportFailure> {
        // Staged sources are immutable and named by their digest: a kept probe is never stale.
        self.probed(source, stop).map(|probe| probe.facts)
    }

    fn export(
        &self,
        job: &ExportJob<'_>,
        stop: &ExportStop,
        progress: &ExportProgress,
    ) -> Result<ExportedFile, ExportFailure> {
        let tools = tools().ok_or(ExportFailure::Unavailable)?;
        let probe = self.probed(job.source, stop)?;
        let stopped = || stop.is_stopped();
        ffmpeg::export(&tools, job, &probe, &stopped, progress)
    }
}

#[cfg(test)]
mod tests;
