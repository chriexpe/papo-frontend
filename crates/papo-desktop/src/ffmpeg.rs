//! `FFmpeg` and `ffprobe`, supervised: the tools taken only from trusted system directories,
//! what they can do here (copy, and encode in software with `libx264` and AAC, decoding H.264),
//! and the probe and export jobs the SDK's exporter port asks for (`jobs`). No hardware encoder
//! or decoder is ever asked for.
//!
//! Owns the processes: one owned child per call, never through a shell, local files only,
//! bounded output, deadlines, stop, kill and reap (`run`); the arguments (`args`); reading the
//! tools' output (`probe`, `progress`, `records`); and checking an output before the SDK takes
//! it (`check`). The SDK owns the plan, scratch space, staging and verification;
//! `media_export` is the port's implementation over this module.
//!
//! Transplanted code: `run.rs` and `progress.rs` from `DeepShrink`, `records.rs` and `probe.rs`
//! from Vidcord, both MIT; each file's header names its source revision, and the licences sit
//! beside them (`ffmpeg/LICENSE-*.txt`).

mod args;
mod check;
pub(crate) mod jobs;
mod probe;
mod progress;
mod records;
mod run;

pub(crate) use jobs::{export, probe};

use run::{Run, RunError, Stdout};
use std::path::PathBuf;
use std::time::Duration;

/// How long a capability check may take.
const CHECK_DEADLINE: Duration = Duration::from_secs(20);

/// The tools found here and what they can do.
#[derive(Clone, Debug)]
pub(crate) struct Tools {
    pub(crate) ffmpeg: PathBuf,
    pub(crate) ffprobe: PathBuf,
    /// `nice`, to run exports below the interface's priority, when present.
    pub(crate) nice: Option<PathBuf>,
    /// Software H.264 and AAC encoding and H.264 decoding work.
    pub(crate) encode: bool,
}

/// A check that ran out of time: the machine was too busy to tell, so the answer is not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Inconclusive;

impl Tools {
    /// Finds the tools and checks what they do; `None` without `ffmpeg` and `ffprobe` that run.
    /// Blocking: runs the tools.
    ///
    /// # Errors
    /// [`Inconclusive`] when a check timed out: ask again later.
    pub(crate) fn find() -> Result<Option<Self>, Inconclusive> {
        let (Some(ffmpeg), Some(ffprobe)) =
            (run::trusted_tool("ffmpeg"), run::trusted_tool("ffprobe"))
        else {
            return Ok(None);
        };
        let version = ["-hide_banner", "-loglevel", "error", "-version"];
        if !checked(&quiet(&ffmpeg, &version))? || !checked(&quiet(&ffprobe, &version))? {
            log::info!("media tools present but not running: video editing is off");
            return Ok(None);
        }
        let encode = encodes(&ffmpeg)?;
        log::info!("media tools found; software encoding available: {encode}");
        Ok(Some(Self {
            ffmpeg,
            ffprobe,
            nice: run::trusted_tool("nice"),
            encode,
        }))
    }
}

/// Whether a check passed; a timeout tells nothing.
fn checked<T>(outcome: &Result<T, RunError>) -> Result<bool, Inconclusive> {
    match outcome {
        Ok(_) => Ok(true),
        Err(RunError::TimedOut) => Err(Inconclusive),
        Err(_) => Ok(false),
    }
}

/// Whether a one-frame software encode to H.264 and AAC works, and H.264 can be decoded: the
/// Flatpak runtime without its codecs extension, or Fedora's `ffmpeg-free`, can copy but not
/// re-encode.
fn encodes(ffmpeg: &PathBuf) -> Result<bool, Inconclusive> {
    let one_frame = checked(&quiet(
        ffmpeg,
        &[
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=64x64:d=0.1",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "0.1",
            "-c:v",
            "libx264",
            "-c:a",
            "aac",
            "-f",
            "null",
            "-",
        ],
    ))?;
    let decoders = match quiet(ffmpeg, &["-hide_banner", "-loglevel", "error", "-decoders"]) {
        Ok(listing) => listing
            .split(|byte| *byte == b'\n')
            .any(|line| line.split(|byte| *byte == b' ').any(|word| word == b"h264")),
        Err(RunError::TimedOut) => return Err(Inconclusive),
        Err(_) => false,
    };
    Ok(one_frame && decoders)
}

/// Runs `tool` with `args` to its end within the check deadline; its stdout when it succeeded.
fn quiet(tool: &PathBuf, args: &[&str]) -> Result<Vec<u8>, RunError> {
    let never = || false;
    Run {
        tool,
        args: args.iter().map(std::ffi::OsString::from).collect(),
        deadline: CHECK_DEADLINE,
        stopped: &never,
        stdout: Stdout::Capture {
            max_bytes: 4 * 1024 * 1024,
        },
        redact: Vec::new(),
        nice: None,
    }
    .run()
    .inspect_err(|error| {
        if !matches!(error, RunError::Spawn(_)) {
            log::debug!("a media tool check failed: {}", describe(error));
        }
    })
}

/// A run's failure for the log: its class and the tool's last lines, paths already taken out.
fn describe(error: &RunError) -> String {
    match error {
        RunError::Failed(lines) => format!("failed: {}", lines.join(" | ")),
        other => format!("{other:?}"),
    }
}
