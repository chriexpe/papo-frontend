//! The exporter port's calls over the tools: probing a source (its facts and keyframes), and
//! running a job (a copy, or a one- or two-pass re-encode) then checking what it wrote before
//! the SDK takes it. Every call is a supervised child (`run`) with its own deadline.

use super::args::{self, Job, SourceFormat};
use super::check;
use super::probe::{self, ProbeError};
use super::progress::Progress;
use super::run::{Run, RunError, Stdout};
use super::{Tools, describe};
use papo_sdk::{
    AudioCoding, ExportFailure, ExportJob, ExportKind, ExportProgress, ExportedFile, MediaFacts,
    VideoCoding,
};
use std::ffi::OsString;
use std::io::Read;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Duration;

const PROBE_DEADLINE: Duration = Duration::from_secs(20);
const KEYFRAME_DEADLINE: Duration = Duration::from_secs(90);
const PROBE_BYTES: usize = 1024 * 1024;
/// A packet list's bound: a line per packet, an hour of 60 fps video and audio in a few MiB.
const PACKET_LIST_BYTES: usize = 64 * 1024 * 1024;
/// A job's deadline: this much, plus `JOB_MICROS_PER_MEDIA_MICRO` times the media it writes.
const JOB_BASE: Duration = Duration::from_secs(120);
const JOB_MICROS_PER_MEDIA_MICRO: u32 = 12;
const JOB_MOST: Duration = Duration::from_hours(4);
/// The decoding check reads this much of the output.
const DECODE_CHECK_SECONDS: &str = "3";

/// What a probe read, kept for the jobs on the same source.
#[derive(Clone, Debug)]
pub(crate) struct Probe {
    pub(crate) facts: MediaFacts,
    video_index: Option<u64>,
    format: SourceFormat,
}

/// Reads `source`'s facts and keyframes.
pub(crate) fn probe(
    tools: &Tools,
    source: &Path,
    stopped: &dyn Fn() -> bool,
) -> Result<Probe, ExportFailure> {
    let format = sniff(source)?;
    let size_bytes = std::fs::metadata(source)
        .map_err(|error| ExportFailure::Io(error.kind()))?
        .len();
    let json = ffprobe(
        tools,
        source,
        format,
        stopped,
        &json_entries(),
        PROBE_DEADLINE,
        PROBE_BYTES,
    )?;
    let probed = probe::parse(&json, size_bytes).map_err(probe_failure)?;
    let mut facts = probed.facts;
    if let Some(index) = probed.video_index {
        let mut entries = vec!["-select_streams".into(), index.to_string().into()];
        entries.extend(packet_entries("pts_time,flags"));
        let listing = ffprobe(
            tools,
            source,
            format,
            stopped,
            &entries,
            KEYFRAME_DEADLINE,
            PACKET_LIST_BYTES,
        )?;
        facts.keyframes_us = probe::keyframes(&listing, probed.start_seconds)
            .map_err(probe_failure)?
            .into();
    }
    Ok(Probe {
        facts,
        video_index: probed.video_index,
        format,
    })
}

/// Runs `job` on the source `probed` described, then checks the output.
pub(crate) fn export(
    tools: &Tools,
    job: &ExportJob<'_>,
    probed: &Probe,
    stopped: &dyn Fn() -> bool,
    progress: &ExportProgress,
) -> Result<ExportedFile, ExportFailure> {
    let built = Job {
        source: job.source,
        format: probed.format,
        output: job.output,
        range: job.range,
        max_bytes: job.max_bytes,
    };
    let kept_us = match job.range {
        Some(range) if range.end_us <= range.start_us => return Err(ExportFailure::Unsupported),
        Some(range) => range.end_us - range.start_us,
        None => probed.facts.duration_us,
    };
    if matches!(job.kind, ExportKind::Remux)
        && probed.format == SourceFormat::Webm
        && !webm_carries(&probed.facts)
    {
        // A `WebM` label on codecs `WebM` doesn't carry: its copy has no container to go in.
        return Err(ExportFailure::Unsupported);
    }
    let passes = args::passes(job.kind);
    // Pass one writes exactly two x264 statistics files (text and mbtree), through temporary
    // names renamed at completion. Pass two only reads them. Use a fresh private directory
    // with a fixed name so even an unlink failure cannot stack more logs on a later attempt.
    let logs = (passes == 2)
        .then(|| {
            tempfile::Builder::new()
                .prefix("x264-passes")
                .rand_bytes(0)
                .tempdir_in(job.scratch)
        })
        .transpose()
        .map_err(|e| ExportFailure::Io(e.kind()))?;
    let passlog = logs.as_ref().map(|dir| dir.path().join("x264"));
    let deadline = deadline(kept_us);
    for pass in 1..=passes {
        let arguments = match job.kind {
            ExportKind::Remux => args::remux(&built),
            ExportKind::Encode(settings) => {
                let video = probed.facts.video.ok_or(ExportFailure::Unsupported)?;
                let index = probed.video_index.ok_or(ExportFailure::Unsupported)?;
                let pass_number = if passes == 2 { pass } else { 0 };
                args::encode(
                    &built,
                    settings,
                    index,
                    video.display_width >= video.display_height,
                    pass_number,
                    passlog.as_deref().unwrap_or(job.scratch),
                    threads(),
                )
            }
            _ => return Err(ExportFailure::Unsupported),
        };
        let mut on_progress = |reading: Progress| {
            if let Progress::OutTimeUs(done) = reading {
                let before = u64::from(pass - 1).saturating_mul(kept_us);
                progress.report(
                    before.saturating_add(done.min(kept_us)),
                    u64::from(passes).saturating_mul(kept_us),
                );
            }
        };
        let writing_logs = passes == 2 && pass == 1;
        let limit = if writing_logs {
            work_file_limit(job)?
        } else {
            job.max_bytes
        };
        Run {
            tool: &tools.ffmpeg,
            args: arguments,
            deadline,
            stopped,
            stdout: Stdout::Progress(&mut on_progress),
            redact: redact(&[job.source, job.output, job.scratch]),
            nice: tools.nice.as_deref(),
        }
        .run_with_limit(Some(limit))
        .map_err(|error| match error {
            RunError::Io(std::io::ErrorKind::FileTooLarge) if writing_logs => {
                ExportFailure::Io(std::io::ErrorKind::QuotaExceeded)
            }
            RunError::Io(std::io::ErrorKind::FileTooLarge) => ExportFailure::OverLimit,
            other => run_failure(other),
        })?;
    }
    if let Some(logs) = logs {
        logs.close().map_err(|e| ExportFailure::Io(e.kind()))?;
    }
    let written = std::fs::metadata(job.output)
        .map_err(|error| ExportFailure::Io(error.kind()))?
        .len();
    if written > job.max_bytes {
        return Err(ExportFailure::OverLimit);
    }
    let (output, lead_us) = verify(tools, job, probed, stopped)?;
    let lead_us = if matches!(job.kind, ExportKind::Remux) {
        lead_us
    } else {
        0
    };
    Ok(ExportedFile::new(output.duration_us).leading(lead_us))
}

/// Whether `WebM` can carry the source's streams (VP8, VP9 or AV1; Opus or Vorbis).
fn webm_carries(facts: &MediaFacts) -> bool {
    let video = facts.video.as_ref().is_none_or(|video| {
        matches!(
            video.codec,
            VideoCoding::Vp8 | VideoCoding::Vp9 | VideoCoding::Av1
        )
    });
    let audio = facts
        .audio
        .iter()
        .all(|audio| matches!(audio.codec, AudioCoding::Opus | AudioCoding::Vorbis));
    video && audio
}

/// Checks the output: its facts against the source's and the range, nothing hidden by an edit
/// list, and its first seconds decoding without an error.
fn verify(
    tools: &Tools,
    job: &ExportJob<'_>,
    probed: &Probe,
    stopped: &dyn Fn() -> bool,
) -> Result<(MediaFacts, u64), ExportFailure> {
    let output = probe(tools, job.output, stopped)?;
    let bad = |mismatch: check::Mismatch| {
        log::warn!("an export's output failed its check: {mismatch:?}");
        ExportFailure::BadOutput
    };
    check::compare(&probed.facts, &output.facts, job.range).map_err(bad)?;
    if let ExportKind::Encode(settings) = job.kind {
        check::planned(&output.facts, &settings).map_err(bad)?;
    }
    let packets = packet_entries("codec_type,pts_time,flags");
    let shown = ffprobe(
        tools,
        job.output,
        output.format,
        stopped,
        &packets,
        KEYFRAME_DEADLINE,
        PACKET_LIST_BYTES,
    )?;
    let stored = if output.format.demuxer() == "mov" {
        let mut ignoring: Vec<OsString> = vec!["-ignore_editlist".into(), "1".into()];
        ignoring.extend(packets);
        ffprobe(
            tools,
            job.output,
            output.format,
            stopped,
            &ignoring,
            KEYFRAME_DEADLINE,
            PACKET_LIST_BYTES,
        )?
    } else {
        shown.clone()
    };
    let slack = check::Slack::for_source(&probed.facts);
    let lead_us = check::hidden(&shown, &stored, slack).map_err(bad)?;
    if tools.encode {
        decodes(tools, job.output, output.format, stopped)?;
    }
    Ok((output.facts, lead_us))
}

/// Decodes the output's first seconds, failing at the first error.
fn decodes(
    tools: &Tools,
    output: &Path,
    format: SourceFormat,
    stopped: &dyn Fn() -> bool,
) -> Result<(), ExportFailure> {
    let mut arguments: Vec<OsString> = [
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-xerror",
        "-protocol_whitelist",
        "file",
        "-f",
        format.demuxer(),
        "-t",
        DECODE_CHECK_SECONDS,
        "-i",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    arguments.push(file(output));
    arguments.extend(
        ["-map", "0:v:0?", "-map", "0:a?", "-f", "null", "-"]
            .iter()
            .map(OsString::from),
    );
    Run {
        tool: &tools.ffmpeg,
        args: arguments,
        deadline: PROBE_DEADLINE * 3,
        stopped,
        stdout: Stdout::Capture {
            max_bytes: 64 * 1024,
        },
        redact: redact(&[output]),
        nice: tools.nice.as_deref(),
    }
    .run()
    .map(drop)
    .map_err(|error| {
        log::warn!("an export's output did not decode: {}", describe(&error));
        ExportFailure::BadOutput
    })
}

fn ffprobe(
    tools: &Tools,
    path: &Path,
    format: SourceFormat,
    stopped: &dyn Fn() -> bool,
    entries: &[OsString],
    deadline: Duration,
    max_bytes: usize,
) -> Result<Vec<u8>, ExportFailure> {
    let mut arguments: Vec<OsString> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-protocol_whitelist",
        "file",
        "-probesize",
        "10000000",
        "-analyzeduration",
        "5000000",
        "-f",
        format.demuxer(),
    ]
    .iter()
    .map(OsString::from)
    .collect();
    arguments.extend(entries.iter().cloned());
    arguments.extend(["-i".into(), file(path)]);
    Run {
        tool: &tools.ffprobe,
        args: arguments,
        deadline,
        stopped,
        stdout: Stdout::Capture { max_bytes },
        redact: redact(&[path]),
        nice: None,
    }
    .run()
    .map_err(run_failure)
}

fn json_entries() -> Vec<OsString> {
    [
        "-print_format",
        "json",
        "-show_entries",
        "format=duration,start_time,bit_rate,format_name:stream=index,codec_name,codec_type,\
         width,height,avg_frame_rate,r_frame_rate,sample_aspect_ratio,display_aspect_ratio,\
         bit_rate,channels,sample_rate,pix_fmt,color_transfer,color_primaries,\
         bits_per_raw_sample:stream_side_data_list:stream_disposition=attached_pic",
    ]
    .iter()
    .map(OsString::from)
    .collect()
}

fn packet_entries(fields: &str) -> Vec<OsString> {
    vec![
        "-show_entries".into(),
        format!("packet={fields}").into(),
        "-of".into(),
        "csv=p=0".into(),
    ]
}

/// The file's format from its first bytes.
fn sniff(path: &Path) -> Result<SourceFormat, ExportFailure> {
    let mut head = [0_u8; 64];
    let mut file = std::fs::File::open(path).map_err(|error| ExportFailure::Io(error.kind()))?;
    let read = file
        .read(&mut head)
        .map_err(|error| ExportFailure::Io(error.kind()))?;
    SourceFormat::sniff(&head[..read]).ok_or(ExportFailure::Unsupported)
}

fn file(path: &Path) -> OsString {
    let mut named = OsString::from("file:");
    named.push(path.as_os_str());
    named
}

fn redact(paths: &[&Path]) -> Vec<String> {
    paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

/// Half the processors for the encoder, at least one and at most eight: the interface and a
/// call keep the rest.
fn threads() -> usize {
    std::thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .div_ceil(2)
        .clamp(1, 8)
}

fn deadline(kept_us: u64) -> Duration {
    let media = Duration::from_micros(kept_us).saturating_mul(JOB_MICROS_PER_MEDIA_MICRO);
    (JOB_BASE + media).min(JOB_MOST)
}

fn probe_failure(error: ProbeError) -> ExportFailure {
    log::debug!("a probe's output was not usable: {error:?}");
    ExportFailure::Unsupported
}

#[cfg(unix)]
fn work_file_limit(job: &ExportJob<'_>) -> Result<u64, ExportFailure> {
    let block = std::fs::metadata(job.scratch)
        .map_err(|e| ExportFailure::Io(e.kind()))?
        .blksize()
        .max(1);
    Ok((job.max_work_bytes / 2 / block) * block)
}

#[cfg(not(unix))]
fn work_file_limit(_: &ExportJob<'_>) -> Result<u64, ExportFailure> {
    Err(ExportFailure::Unavailable)
}

fn run_failure(error: RunError) -> ExportFailure {
    match error {
        RunError::Spawn(std::io::ErrorKind::NotFound) => ExportFailure::Unavailable,
        RunError::Spawn(kind) | RunError::Io(kind) => ExportFailure::Io(kind),
        RunError::Stopped => ExportFailure::Stopped,
        RunError::TimedOut => ExportFailure::TimedOut,
        RunError::TooMuchOutput => ExportFailure::Failed,
        RunError::Failed(lines) => {
            let unsupported = lines.iter().any(|line| {
                line.contains("not found")
                    || line.contains("Invalid data found")
                    || line.contains("not currently supported in container")
                    || line.contains("could not find codec parameters")
            });
            log::warn!("a media tool failed: {}", lines.join(" | "));
            if unsupported {
                ExportFailure::Unsupported
            } else {
                ExportFailure::Failed
            }
        }
    }
}
