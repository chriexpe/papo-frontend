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
use std::sync::{Mutex, OnceLock, PoisonError};

/// `FFmpeg` as the SDK's exporter.
#[derive(Default)]
pub(crate) struct FfmpegExporter {
    tools: OnceLock<Option<Tools>>,
    last: Mutex<Option<(PathBuf, ffmpeg::jobs::Probe)>>,
}

impl FfmpegExporter {
    fn tools(&self) -> Option<&Tools> {
        self.tools.get_or_init(Tools::find).as_ref()
    }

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
        let tools = self.tools().ok_or(ExportFailure::Unavailable)?;
        let stopped = || stop.is_stopped();
        let probe = ffmpeg::probe(tools, source, &stopped)?;
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((source.to_path_buf(), probe.clone()));
        Ok(probe)
    }
}

impl MediaExporter for FfmpegExporter {
    fn capabilities(&self) -> ExportCapabilities {
        self.tools()
            .map_or_else(ExportCapabilities::default, |tools| {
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
        let tools = self.tools().ok_or(ExportFailure::Unavailable)?;
        let probe = self.probed(job.source, stop)?;
        let stopped = || stop.is_stopped();
        ffmpeg::export(tools, job, &probe, &stopped, progress)
    }
}

#[cfg(test)]
mod tests;
