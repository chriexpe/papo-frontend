//! The exporter a platform injects (`ClientConfig::media_exporter`; `FFmpeg` on the desktop): a
//! probe that reads a source's facts, and jobs that cut or re-encode it into a file the SDK then
//! stages, cleans and verifies. Blocking calls: the SDK runs them on its own blocking workers,
//! one heavy job at a time per client.

use super::{FrameRate, MediaFacts};
use crate::TrimRange;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Peak total bytes the SDK reserves for an export's auxiliary files, in addition to its output.
pub const MAX_EXPORT_WORK_BYTES: u64 = 32 * 1024 * 1024;

/// The platform's media exporter.
///
/// It reads only the local file it is given (no network, no other files the source names) and
/// writes only `job.output` and inside `job.scratch`; the SDK made both private and removes them
/// afterwards. The exporter enforces both limits while it writes, including writes by native
/// subprocesses. It owns its auxiliary files through cancellation, failure and successful
/// completion. A later step can reuse the job's scratch directory. Every call returns soon
/// after `stop` says so, leaving no process or auxiliary files behind.
pub trait MediaExporter: Send + Sync {
    /// What it can do here (its tools and encoders present). Cheap after the first call.
    fn capabilities(&self) -> ExportCapabilities;

    /// Reads `source`'s facts, keyframes included, within its own deadline.
    ///
    /// # Errors
    /// Why it couldn't: [`ExportFailure::Unsupported`] for a file its tools don't read as media.
    fn probe(&self, source: &Path, stop: &ExportStop) -> Result<MediaFacts, ExportFailure>;

    /// Writes `job`'s output, reporting progress as it goes.
    ///
    /// A [`ExportKind::Remux`] copies every stream of the kept part into the source's own
    /// container, starting at the keyframe at or before the range's start, keeping the file's
    /// metadata. A [`ExportKind::Encode`] writes H.264 and AAC in MP4, every audio stream, the
    /// range exactly. Either way the output hides nothing outside the range: no edit list or
    /// pre-roll keeps excluded frames or samples, beyond an encoder's own priming.
    ///
    /// # Errors
    /// [`ExportFailure::OverLimit`] once the output passes `job.max_bytes` (the job stops
    /// there), [`ExportFailure::Io`] with [`std::io::ErrorKind::QuotaExceeded`] when auxiliary
    /// work exceeds `job.max_work_bytes`, and [`ExportFailure::Stopped`] when `stop` said so.
    fn export(
        &self,
        job: &ExportJob<'_>,
        stop: &ExportStop,
        progress: &ExportProgress,
    ) -> Result<ExportedFile, ExportFailure>;
}

/// What an exporter can do on this device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExportCapabilities {
    /// It can probe and copy streams (trimming without re-encoding).
    pub remux: bool,
    /// It can also decode and re-encode to H.264 and AAC (exact cuts, sizes).
    pub encode: bool,
}

impl ExportCapabilities {
    /// Capabilities as stated.
    #[must_use]
    pub const fn new(remux: bool, encode: bool) -> Self {
        Self { remux, encode }
    }
}

/// One export to run.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct ExportJob<'a> {
    /// The source, read only.
    pub source: &'a Path,
    /// Where to write the result: a new file in a private directory.
    pub output: &'a Path,
    /// A private directory for anything else the job writes (two-pass logs).
    pub scratch: &'a Path,
    /// The part kept, on the timeline of [`MediaFacts::duration_us`]; `None` keeps all of it.
    pub range: Option<TrimRange>,
    /// Copy or re-encode.
    pub kind: ExportKind,
    /// The output may not pass this many bytes; past it the job stops with
    /// [`ExportFailure::OverLimit`].
    pub max_bytes: u64,
    /// Maximum simultaneous auxiliary file allocation under `scratch`, across all passes.
    pub max_work_bytes: u64,
}

impl<'a> ExportJob<'a> {
    /// A job as stated, for an exporter's own tests and tools.
    #[must_use]
    pub const fn new(
        source: &'a Path,
        output: &'a Path,
        scratch: &'a Path,
        range: Option<TrimRange>,
        kind: ExportKind,
        max_bytes: u64,
    ) -> Self {
        Self {
            source,
            output,
            scratch,
            range,
            kind,
            max_bytes,
            max_work_bytes: MAX_EXPORT_WORK_BYTES,
        }
    }
}

/// How a job writes its output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExportKind {
    /// Copy the streams, in the source's container.
    Remux,
    /// Re-encode to H.264 and AAC in MP4.
    Encode(EncodeSettings),
}

/// How a re-encode is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct EncodeSettings {
    /// The video's rate control.
    pub video: VideoRate,
    /// The shorter side to scale to, in pixels, keeping the aspect; `None` keeps the source's.
    pub short_side: Option<u32>,
    /// Bits per second for each audio stream (AAC).
    pub audio_bps: u32,
    /// At most this many frames a second: frames dropped (never duplicated), each kept at its
    /// own time, so the length and sync hold. `None` keeps every frame.
    pub frame_rate: Option<FrameCap>,
}

/// A frame-rate cap: the rate sent, and how it is reached. A frame is kept only when it comes
/// at least `min_gap_us` after the last kept one, at its own time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FrameCap {
    /// The rate sent, at most.
    pub rate: FrameRate,
    /// The least time between two kept frames, in microseconds: for a constant source, half a
    /// source frame short of the frames dropped between (60 → 30 keeps frames 25 ms apart or
    /// more), so a frame a millisecond early is still kept and never two are dropped in a row.
    pub min_gap_us: u32,
}

impl FrameCap {
    /// A cap at `rate`, frames kept `min_gap_us` apart or more.
    #[must_use]
    pub const fn new(rate: FrameRate, min_gap_us: u32) -> Self {
        Self { rate, min_gap_us }
    }
}

impl EncodeSettings {
    /// Settings as stated.
    #[must_use]
    pub const fn new(video: VideoRate, short_side: Option<u32>, audio_bps: u32) -> Self {
        Self {
            video,
            short_side,
            audio_bps,
            frame_rate: None,
        }
    }

    /// These settings, held to `cap`.
    #[must_use]
    pub const fn at_most(mut self, cap: FrameCap) -> Self {
        self.frame_rate = Some(cap);
        self
    }
}

/// A video encode's rate control (software H.264).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum VideoRate {
    /// Two passes at an average of `bps`: how a size is met.
    TwoPass {
        /// Bits per second.
        bps: u64,
    },
    /// One pass at a constant quality (CRF), with no size goal.
    Quality {
        /// The constant rate factor; lower is better.
        crf: u8,
    },
}

/// What an export wrote, as read back from the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExportedFile {
    /// The output's length, in microseconds.
    pub duration_us: u64,
    /// How long before the range's start the output begins, in microseconds: a copy cut on a
    /// keyframe keeps its audio from the keyframe's decode time, a B-frame delay or so earlier.
    /// Zero for a re-encode.
    pub lead_us: u64,
}

impl ExportedFile {
    /// An output of `duration_us` that begins exactly at the range's start.
    #[must_use]
    pub const fn new(duration_us: u64) -> Self {
        Self {
            duration_us,
            lead_us: 0,
        }
    }

    /// The output begins `lead_us` before the range's start.
    #[must_use]
    pub const fn leading(mut self, lead_us: u64) -> Self {
        self.lead_us = lead_us;
        self
    }

    /// The part of the source the output holds, on the source's timeline: what a lossless cut
    /// really kept, measured.
    #[must_use]
    pub fn kept(&self, range: Option<TrimRange>) -> TrimRange {
        let asked_start = range.map_or(0, |range| range.start_us);
        let start_us = asked_start.saturating_sub(self.lead_us);
        TrimRange {
            start_us,
            end_us: start_us.saturating_add(self.duration_us),
        }
    }
}

/// Why a probe or an export failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExportFailure {
    /// The tools it needs are missing here.
    #[error("media tools unavailable")]
    Unavailable,
    /// The source isn't media its tools read, or holds what the job can't carry.
    #[error("media not supported")]
    Unsupported,
    /// The output passed the job's byte limit.
    #[error("output over its limit")]
    OverLimit,
    /// The output didn't check out (wrong length, hidden content, no frames).
    #[error("output failed its check")]
    BadOutput,
    /// It ran past its deadline.
    #[error("media tool timed out")]
    TimedOut,
    /// It was told to stop.
    #[error("export stopped")]
    Stopped,
    /// The tool failed.
    #[error("media tool failed")]
    Failed,
    /// Reading the source or writing the output failed.
    #[error("media io failed ({0:?})")]
    Io(std::io::ErrorKind),
}

/// Tells an exporter to stop: the person cancelled, the edit changed, or the account or client
/// closed.
#[derive(Clone, Debug)]
pub struct ExportStop {
    /// The preparation's own: every handle dropped, or its message discarded.
    job: CancellationToken,
    /// The account's: signed out, removed, or the client closing.
    account: CancellationToken,
}

impl ExportStop {
    pub(crate) const fn new(job: CancellationToken, account: CancellationToken) -> Self {
        Self { job, account }
    }

    /// A stop nobody will ever ask for, for an exporter's own tests.
    #[must_use]
    pub fn never() -> Self {
        Self::new(CancellationToken::new(), CancellationToken::new())
    }

    /// A stop and the call that asks for it, for an exporter's own tests.
    pub fn pair() -> (Self, impl Fn() + Send + Sync + 'static) {
        let job = CancellationToken::new();
        let trigger = job.clone();
        let stop = move || {
            trigger.cancel();
        };
        (Self::new(job, CancellationToken::new()), stop)
    }

    /// Whether to stop now. Poll it often (every 100 ms or so) while a tool runs.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.job.is_cancelled() || self.account.is_cancelled()
    }
}

/// Where an export has got to, for the client's ring. Cheap to call often: it publishes only
/// whole-percent changes, and never goes backwards.
#[derive(Clone, Debug)]
pub struct ExportProgress {
    sender: Arc<watch::Sender<u16>>,
    /// This job's share of the whole preparation, in thousandths: `from` to `to`.
    from: u16,
    to: u16,
    last: Arc<AtomicU16>,
}

impl ExportProgress {
    pub(crate) fn new(sender: Arc<watch::Sender<u16>>, from: u16, to: u16) -> Self {
        let last = Arc::new(AtomicU16::new(*sender.borrow()));
        Self {
            sender,
            from,
            to,
            last,
        }
    }

    /// A progress nobody watches, for an exporter's own tests.
    #[must_use]
    pub fn unwatched() -> Self {
        Self::new(Arc::new(watch::channel(0).0), 0, 1000)
    }

    /// `done` of `total` (in the same unit, microseconds of output for instance).
    pub fn report(&self, done: u64, total: u64) {
        if total == 0 {
            return;
        }
        let share = u64::from(self.to.saturating_sub(self.from));
        let within = done.min(total).saturating_mul(share) / total;
        let permille = self
            .from
            .saturating_add(u16::try_from(within).unwrap_or(u16::MAX))
            .min(1000);
        // Whole percents only; never backwards (a second pass restarts its own clock).
        let previous = self.last.load(Ordering::Relaxed);
        if permille / 10 <= previous / 10 {
            return;
        }
        self.last.store(permille, Ordering::Relaxed);
        self.sender.send_replace(permille);
    }

    /// The share `[from, to)` of this progress, for a job that is one of several.
    pub(crate) fn part(&self, from: u16, to: u16) -> Self {
        Self {
            sender: Arc::clone(&self.sender),
            from,
            to,
            last: Arc::clone(&self.last),
        }
    }
}

#[cfg(test)]
mod tests {
    //! Progress must stay monotonic and in whole percents, however a job reports it.

    use super::*;

    #[test]
    fn progress_publishes_whole_percents_forward_only() {
        let (sender, receiver) = watch::channel(0);
        let progress = ExportProgress::new(Arc::new(sender), 0, 1000);
        progress.report(5, 1000);
        assert_eq!(*receiver.borrow(), 0, "half a percent is not published");
        progress.report(500, 1000);
        assert_eq!(*receiver.borrow(), 500);
        progress.report(100, 1000);
        assert_eq!(*receiver.borrow(), 500, "never backwards");
        progress.report(2000, 1000);
        assert_eq!(*receiver.borrow(), 1000, "clamped to done");
    }

    #[test]
    fn a_part_reports_inside_its_share() {
        let (sender, receiver) = watch::channel(0);
        let whole = ExportProgress::new(Arc::new(sender), 0, 1000);
        let second = whole.part(500, 1000);
        second.report(1, 2);
        assert_eq!(*receiver.borrow(), 750);
        assert_eq!(whole.part(0, 500).sender.borrow().to_owned(), 750);
    }
}
