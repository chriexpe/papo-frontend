//! A scriptable exporter for SDK and client tests: no tools, no clock. A test says what the
//! probe reads and what each job writes, can hold jobs until it lets them go, and sees every job
//! asked for and every stop observed.

use super::{
    ExportCapabilities, ExportFailure, ExportJob, ExportKind, ExportProgress, ExportStop,
    ExportedFile, MediaExporter, MediaFacts,
};
use crate::TrimRange;
use std::{
    collections::VecDeque,
    path::Path,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// How often a held job looks at its stop.
const STOP_POLL: Duration = Duration::from_millis(2);

/// The fake exporter. Cheap to clone; clones share their script and log.
#[derive(Clone)]
pub struct FakeMediaExporter {
    inner: Arc<(Mutex<Script>, Condvar)>,
}

struct Script {
    capabilities: ExportCapabilities,
    facts: Option<MediaFacts>,
    outputs: VecDeque<Result<Vec<u8>, ExportFailure>>,
    held: bool,
    jobs: Vec<FakeJob>,
    stopped: usize,
}

/// One job the fake was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FakeJob {
    /// The part kept.
    pub range: Option<TrimRange>,
    /// Copy or re-encode.
    pub kind: ExportKind,
    /// The job's byte limit.
    pub max_bytes: u64,
}

impl FakeMediaExporter {
    /// An exporter with these capabilities and nothing scripted: its probe fails until
    /// [`Self::probe_as`].
    #[must_use]
    pub fn new(capabilities: ExportCapabilities) -> Self {
        Self {
            inner: Arc::new((
                Mutex::new(Script {
                    capabilities,
                    facts: None,
                    outputs: VecDeque::new(),
                    held: false,
                    jobs: Vec::new(),
                    stopped: 0,
                }),
                Condvar::new(),
            )),
        }
    }

    fn script(&self) -> MutexGuard<'_, Script> {
        self.inner.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What every probe reads.
    pub fn probe_as(&self, facts: MediaFacts) {
        self.script().facts = Some(facts);
    }

    /// What the next job writes; jobs with nothing left to write fail.
    pub fn then_write(&self, bytes: Vec<u8>) {
        self.script().outputs.push_back(Ok(bytes));
    }

    /// How the next job fails.
    pub fn then_fail(&self, failure: ExportFailure) {
        self.script().outputs.push_back(Err(failure));
    }

    /// Holds every job from now on, reported halfway, until [`Self::release`] (or its stop).
    pub fn hold(&self) {
        self.script().held = true;
    }

    /// Lets held jobs go on.
    pub fn release(&self) {
        self.script().held = false;
        self.inner.1.notify_all();
    }

    /// Every job asked for, in order.
    #[must_use]
    pub fn jobs(&self) -> Vec<FakeJob> {
        self.script().jobs.clone()
    }

    /// How many jobs saw their stop and returned.
    #[must_use]
    pub fn stopped(&self) -> usize {
        self.script().stopped
    }
}

impl MediaExporter for FakeMediaExporter {
    fn capabilities(&self) -> ExportCapabilities {
        self.script().capabilities
    }

    fn probe(&self, _source: &Path, stop: &ExportStop) -> Result<MediaFacts, ExportFailure> {
        if stop.is_stopped() {
            return Err(ExportFailure::Stopped);
        }
        self.script()
            .facts
            .clone()
            .ok_or(ExportFailure::Unsupported)
    }

    fn export(
        &self,
        job: &ExportJob<'_>,
        stop: &ExportStop,
        progress: &ExportProgress,
    ) -> Result<ExportedFile, ExportFailure> {
        let mut script = self.script();
        script.jobs.push(FakeJob {
            range: job.range,
            kind: job.kind,
            max_bytes: job.max_bytes,
        });
        if script.held {
            // Halfway, as a real job reports while it runs.
            progress.report(1, 2);
        }
        while script.held {
            if stop.is_stopped() {
                script.stopped += 1;
                return Err(ExportFailure::Stopped);
            }
            script = self
                .inner
                .1
                .wait_timeout(script, STOP_POLL)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        if stop.is_stopped() {
            script.stopped += 1;
            return Err(ExportFailure::Stopped);
        }
        let output = script.outputs.pop_front().ok_or(ExportFailure::Failed)??;
        let duration_us = match (job.range, &script.facts) {
            (Some(range), _) => range.end_us - range.start_us,
            (None, Some(facts)) => facts.duration_us,
            (None, None) => 0,
        };
        drop(script);
        if u64::try_from(output.len()).unwrap_or(u64::MAX) > job.max_bytes {
            return Err(ExportFailure::OverLimit);
        }
        std::fs::write(job.output, output).map_err(|error| ExportFailure::Io(error.kind()))?;
        progress.report(1, 1);
        Ok(ExportedFile::new(duration_us))
    }
}
