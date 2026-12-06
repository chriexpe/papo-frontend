//! The argument lists of the jobs, built as separate OS strings (no shell ever reads them):
//! every input read through the `file` protocol only, with its demuxer named rather than
//! guessed; a copy keeps every stream but data tracks, and the file's metadata; a re-encode writes H.264 (8-bit
//! 4:2:0, the source's colour tags and frame timing kept) and AAC for every audio stream, in
//! MP4 with its index first. `-fs` bounds what a job may write to scratch space; reaching it is
//! a failure, never a result.

use papo_sdk::{EncodeSettings, ExportKind, TrimRange, VideoRate};
use std::ffi::OsString;
use std::path::Path;

/// What a source file is, from its first bytes: which demuxer reads it and which muxer
/// writes its copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SourceFormat {
    /// ISO media with an MP4 brand.
    Mp4,
    /// ISO media with the `M4A ` brand: audio, and its copy keeps the brand, or a recipient's
    /// server would read it as video.
    M4a,
    /// `QuickTime`.
    Mov,
    /// Matroska.
    Matroska,
    /// `WebM`.
    Webm,
}

impl SourceFormat {
    /// The format of a file starting with `head`; `None` for anything else.
    pub(super) fn sniff(head: &[u8]) -> Option<Self> {
        if head.get(4..8) == Some(b"ftyp") {
            let brand_at = if head.get(..4) == Some(&[0, 0, 0, 1]) {
                16
            } else {
                8
            };
            return Some(match head.get(brand_at..brand_at + 4) {
                Some(b"qt  ") => Self::Mov,
                Some(b"M4A ") => Self::M4a,
                _ => Self::Mp4,
            });
        }
        if matches!(head.get(4..8), Some(b"moov" | b"mdat" | b"wide" | b"free")) {
            return Some(Self::Mov);
        }
        if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
            let webm = head.windows(4).any(|window| window == b"webm");
            return Some(if webm { Self::Webm } else { Self::Matroska });
        }
        None
    }

    /// The demuxer that reads it.
    pub(super) const fn demuxer(self) -> &'static str {
        match self {
            Self::Mp4 | Self::M4a | Self::Mov => "mov",
            Self::Matroska | Self::Webm => "matroska",
        }
    }

    /// The muxer that writes a copy of it.
    const fn muxer(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            // The MP4 muxer that writes the `M4A ` brand.
            Self::M4a => "ipod",
            Self::Mov => "mov",
            Self::Matroska => "matroska",
            Self::Webm => "webm",
        }
    }

    const fn has_index(self) -> bool {
        matches!(self, Self::Mp4 | Self::M4a | Self::Mov)
    }
}

/// How far after a keyframe a copy's seek aims, in microseconds: the keyframe times the probe
/// gave are rounded, and a seek a hair before one would land on the keyframe before it.
const SEEK_PAST_KEYFRAME_US: u64 = 1_000;

/// One job's paths and settings.
pub(super) struct Job<'a> {
    pub(super) source: &'a Path,
    pub(super) format: SourceFormat,
    pub(super) output: &'a Path,
    pub(super) range: Option<TrimRange>,
    pub(super) max_bytes: u64,
}

/// What every `ffmpeg` call starts with: quiet, no stdin, progress on stdout, local files only.
fn common() -> Vec<OsString> {
    [
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-progress",
        "pipe:1",
        "-nostats",
        "-y",
    ]
    .iter()
    .map(OsString::from)
    .collect()
}

/// The source as an input, cut at `range` (`-ss` before `-i`: a keyframe seek for a copy, an
/// accurate one for a re-encode; the length as `-t`).
fn input(job: &Job<'_>, copy: bool) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-protocol_whitelist".into(), "file".into()];
    args.extend(["-f".into(), job.format.demuxer().into()]);
    if let Some(range) = job.range {
        let seek = if copy && range.start_us > 0 {
            range.start_us + SEEK_PAST_KEYFRAME_US
        } else {
            range.start_us
        };
        args.extend(["-ss".into(), seconds(seek).into()]);
    }
    args.extend(["-i".into(), file(job.source)]);
    if let Some(range) = job.range {
        args.extend([
            "-t".into(),
            seconds(range.end_us.saturating_sub(range.start_us)).into(),
        ]);
    }
    args
}

/// A copy of every stream of the kept part, in the source's own container.
pub(super) fn remux(job: &Job<'_>) -> Vec<OsString> {
    let mut args = common();
    args.extend(input(job, true));
    args.extend(
        // Every stream but data tracks (a phone's or camera's sensor and timecode tracks): the
        // muxers refuse the codec-less ones, and nothing a recipient sees is in them.
        [
            "-map",
            "0",
            "-map",
            "-0:d?",
            "-c",
            "copy",
            "-avoid_negative_ts",
            "make_zero",
        ]
        .iter()
        .map(OsString::from),
    );
    if job.format.has_index() {
        args.extend(["-movflags".into(), "+faststart".into()]);
    }
    args.extend(output(job, job.format.muxer()));
    args
}

/// How much of a frame interval a kept frame may come early by: a source's timestamps jitter,
/// and 60 → 30 must keep every other frame, not drift into dropping two in a row.
const FRAME_CAP_TOLERANCE_PERMILLE: u64 = 980;

/// At most `cap` frames a second: a frame is kept only when it comes at least one output
/// interval after the last kept, at its own time. Nothing is duplicated (a slow stretch of a
/// variable-rate recording keeps its own rate) and nothing is retimed, so the length and the
/// sync with the audio hold. `-fps_mode passthrough` then writes each at its time.
fn frame_cap(cap: papo_sdk::FrameRate) -> String {
    let interval_us = u64::from(cap.denominator) * 1_000_000 * FRAME_CAP_TOLERANCE_PERMILLE
        / (u64::from(cap.numerator.max(1)) * 1000);
    format!(
        "select='isnan(prev_selected_t)+gte(t-prev_selected_t\\,{}.{:06})'",
        interval_us / 1_000_000,
        interval_us % 1_000_000
    )
}

/// One pass of a re-encode: `pass` 1 of a two-pass encode writes only its log (no audio, no
/// file), 2 (or 0 for a constant-quality encode) the result.
pub(super) fn encode(
    job: &Job<'_>,
    settings: EncodeSettings,
    video_index: u64,
    landscape: bool,
    pass: u8,
    passlog: &Path,
    threads: usize,
) -> Vec<OsString> {
    let mut args = common();
    // The decoder's threads too: by default it takes every processor.
    args.extend(["-threads".into(), threads.to_string().into()]);
    args.extend(input(job, false));
    args.extend(["-map".into(), format!("0:{video_index}").into()]);
    if pass != 1 {
        args.extend(["-map".into(), "0:a?".into()]);
    }
    args.extend(
        [
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-profile:v",
            "high",
            "-pix_fmt",
            "yuv420p",
            // Frame timing as it is: a variable-rate recording stays variable.
            "-fps_mode",
            "passthrough",
        ]
        .iter()
        .map(OsString::from),
    );
    args.extend(["-threads".into(), threads.to_string().into()]);
    // Fewer frames first, so the scaler sees only those kept.
    let mut filters = Vec::new();
    if let Some(cap) = settings.frame_rate {
        filters.push(frame_cap(cap));
    }
    if let Some(side) = settings.short_side {
        filters.push(if landscape {
            format!("scale=-2:{side}")
        } else {
            format!("scale={side}:-2")
        });
    }
    if !filters.is_empty() {
        args.extend(["-vf".into(), filters.join(",").into()]);
    }
    match settings.video {
        VideoRate::TwoPass { bps } => {
            args.extend(["-b:v".into(), bps.to_string().into()]);
            args.extend(["-pass".into(), pass.to_string().into()]);
            args.extend(["-passlogfile".into(), passlog.as_os_str().to_owned()]);
        }
        VideoRate::Quality { crf } => args.extend(["-crf".into(), crf.to_string().into()]),
        _ => {}
    }
    if pass == 1 {
        args.extend(["-an", "-f", "null", "-"].iter().map(OsString::from));
        return args;
    }
    args.extend(["-c:a".into(), "aac".into()]);
    args.extend(["-b:a".into(), settings.audio_bps.to_string().into()]);
    args.extend(["-movflags".into(), "+faststart".into()]);
    args.extend(output(job, "mp4"));
    args
}

/// Whether a job kind runs in two passes.
pub(super) const fn passes(kind: ExportKind) -> u8 {
    match kind {
        ExportKind::Encode(EncodeSettings {
            video: VideoRate::TwoPass { .. },
            ..
        }) => 2,
        _ => 1,
    }
}

fn output(job: &Job<'_>, muxer: &str) -> Vec<OsString> {
    vec![
        // One byte past the limit: a job that reaches it came out too large.
        "-fs".into(),
        job.max_bytes.saturating_add(1).to_string().into(),
        "-f".into(),
        muxer.into(),
        file(job.output),
    ]
}

/// A path as `FFmpeg` must read it: through the `file` protocol, so a name with a colon or a
/// leading dash is never taken for a protocol or an option.
fn file(path: &Path) -> OsString {
    let mut named = OsString::from("file:");
    named.push(path.as_os_str());
    named
}

/// Microseconds as `FFmpeg`'s seconds, exactly.
fn seconds(micros: u64) -> String {
    format!("{}.{:06}", micros / 1_000_000, micros % 1_000_000)
}

#[cfg(test)]
mod tests {
    //! The arguments that matter for correctness and safety, as `FFmpeg` will read them.

    use super::*;

    fn job(range: Option<TrimRange>) -> Job<'static> {
        Job {
            source: Path::new("/staging/-odd: name"),
            format: SourceFormat::Mp4,
            output: Path::new("/scratch/output"),
            range,
            max_bytes: 1000,
        }
    }

    fn strings(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn a_frame_cap_keeps_frames_an_interval_apart_and_comes_before_the_scale() {
        let cap = papo_sdk::FrameRate::new(60_000, 2002).unwrap();
        let settings =
            EncodeSettings::new(VideoRate::Quality { crf: 24 }, Some(1080), 128_000).at_most(cap);
        let joined = strings(&encode(
            &job(None),
            settings,
            0,
            true,
            0,
            Path::new("/s/x264"),
            4,
        ))
        .join(" ");
        // 98 % of 1/29.97 s: every other frame of 59.94 is kept, never two dropped in a row.
        assert!(
            joined.contains(
                "-vf select='isnan(prev_selected_t)+gte(t-prev_selected_t\\,0.032699)',scale=-2:1080"
            ),
            "{joined}"
        );
        assert!(
            joined.contains("-fps_mode passthrough"),
            "each frame at its own time"
        );
    }

    #[test]
    fn formats_are_told_by_their_first_bytes() {
        assert_eq!(
            SourceFormat::sniff(b"\0\0\0\x20ftypisom"),
            Some(SourceFormat::Mp4)
        );
        assert_eq!(
            SourceFormat::sniff(b"\0\0\0\x1cftypM4A "),
            Some(SourceFormat::M4a)
        );
        assert_eq!(
            SourceFormat::sniff(b"\0\0\0\x14ftypqt  "),
            Some(SourceFormat::Mov)
        );
        assert_eq!(
            SourceFormat::sniff(b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01webm"),
            Some(SourceFormat::Webm)
        );
        assert_eq!(SourceFormat::sniff(b"RIFF....AVI "), None);
    }

    #[test]
    fn a_copy_seeks_just_past_its_keyframe_and_keeps_every_stream_but_data() {
        let args = strings(&remux(&job(Some(TrimRange {
            start_us: 3_096_100,
            end_us: 9_000_000,
        }))));
        let joined = args.join(" ");
        assert!(joined.contains(
            "-protocol_whitelist file -f mov -ss 3.097100 -i file:/staging/-odd: name -t 5.903900"
        ));
        assert!(joined.contains("-map 0 -map -0:d? -c copy -avoid_negative_ts make_zero"));
        assert!(joined.ends_with("-fs 1001 -f mp4 file:/scratch/output"));
    }

    #[test]
    fn a_copy_from_the_start_does_not_seek() {
        let args = strings(&remux(&job(Some(TrimRange {
            start_us: 0,
            end_us: 2_000_000,
        }))));
        assert!(args.iter().any(|arg| arg == "0.000000"));
        assert!(!args.iter().any(|arg| arg == "0.001000"));
    }

    #[test]
    fn a_two_pass_encode_writes_its_log_then_the_file() {
        let settings =
            EncodeSettings::new(VideoRate::TwoPass { bps: 1_200_000 }, Some(720), 128_000);
        let range = Some(TrimRange {
            start_us: 4_300_000,
            end_us: 9_100_000,
        });
        let first = strings(&encode(
            &job(range),
            settings,
            0,
            true,
            1,
            Path::new("/s/x264"),
            4,
        ));
        let joined = first.join(" ");
        assert!(
            joined.contains("-ss 4.300000 -i"),
            "an accurate seek: {joined}"
        );
        assert!(joined.contains("-pass 1 -passlogfile /s/x264"));
        assert!(joined.ends_with("-an -f null -"));
        assert!(joined.contains("-vf scale=-2:720"));
        assert!(joined.contains("-fps_mode passthrough"));
        assert_eq!(
            joined.matches("-threads 4").count(),
            2,
            "the decoder's and the encoder's: {joined}"
        );
        let second = strings(&encode(
            &job(range),
            settings,
            0,
            false,
            2,
            Path::new("/s/x264"),
            4,
        ));
        let joined = second.join(" ");
        assert!(joined.contains("-map 0:0 -map 0:a?"));
        assert!(
            joined.contains("-vf scale=720:-2"),
            "portrait scales its width"
        );
        assert!(joined.contains("-c:a aac -b:a 128000"));
        assert!(joined.ends_with("-fs 1001 -f mp4 file:/scratch/output"));
    }

    #[test]
    fn a_quality_encode_is_one_pass() {
        let settings = EncodeSettings::new(VideoRate::Quality { crf: 18 }, None, 96_000);
        assert_eq!(passes(ExportKind::Encode(settings)), 1);
        assert_eq!(passes(ExportKind::Remux), 1);
        let args = strings(&encode(
            &job(None),
            settings,
            2,
            true,
            0,
            Path::new("/s/x"),
            2,
        ));
        assert!(args.windows(2).any(|pair| pair == ["-crf", "18"]));
        assert!(!args.iter().any(|arg| arg == "-pass" || arg == "-ss"));
    }
}
