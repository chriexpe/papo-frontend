//! The exporter against the real `FFmpeg` on this machine (ignored: run with
//! `cargo test -p papo-desktop -- --ignored media_export`): clips made by `FFmpeg` itself with
//! B-frames and AAC, cut without and with re-encoding, fitted under a size, an M4A cut on its
//! frames, and a stop. `PAPO_EXPORT_CORPUS` may name real files (`:`-separated) to probe and
//! copy-cut as well; their names never reach the log.

use super::*;
use papo_sdk::{EncodeSettings, ExportKind, TrimRange, VideoRate, video_plan};
use std::path::{Path, PathBuf};
use std::process::Command;

fn exporter() -> Option<FfmpegExporter> {
    let exporter = FfmpegExporter::default();
    exporter.capabilities().remux.then_some(exporter)
}

/// A clip from `FFmpeg`'s test sources: `seconds` of 640 × 360 at 30 fps, a keyframe every
/// second, B-frames, AAC stereo.
fn clip(dir: &Path, name: &str, seconds: u32, extra: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let status = Command::new("/usr/bin/ffmpeg")
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i"])
        .arg(format!("testsrc2=s=640x360:r=30:d={seconds}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f=440:d={seconds}"))
        .args([
            "-c:v", "libx264", "-g", "30", "-bf", "2", "-pix_fmt", "yuv420p",
        ])
        .args(["-c:a", "aac", "-ac", "2"])
        .args(extra)
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    path
}

fn run(
    exporter: &FfmpegExporter,
    source: &Path,
    output: &Path,
    scratch: &Path,
    range: Option<TrimRange>,
    kind: ExportKind,
    max_bytes: u64,
) -> Result<ExportedFile, ExportFailure> {
    let job = ExportJob::new(source, output, scratch, range, kind, max_bytes);
    exporter.export(&job, &ExportStop::never(), &ExportProgress::unwatched())
}

#[test]
#[ignore = "runs the system's FFmpeg"]
fn media_export_probes_cuts_and_reencodes_real_clips() {
    let Some(exporter) = exporter() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let source = clip(dir.path(), "source.mp4", 10, &[]);
    let facts = exporter.probe(&source, &ExportStop::never()).unwrap();
    assert_eq!(facts.duration_us / 100_000, 100, "{facts:?}");
    assert_eq!(&facts.keyframes_us[..3], &[0, 1_000_000, 2_000_000]);
    assert_eq!(facts.audio.len(), 1);

    // A lossless cut from 2.5 s: starts on the 2 s keyframe, ends at 6 s.
    let edit = papo_sdk::AttachmentEdit {
        trim: Some(TrimRange {
            start_us: 2_500_000,
            end_us: 6_000_000,
        }),
        ..papo_sdk::AttachmentEdit::default()
    };
    let plan = video_plan::plan(&facts, &edit, exporter.capabilities()).unwrap();
    let step = plan.steps[0];
    let output = dir.path().join("copy");
    let copied = run(
        &exporter,
        &source,
        &output,
        dir.path(),
        step.range,
        step.kind,
        plan.max_bytes,
    )
    .unwrap();
    // What it kept, measured: the audio from the keyframe's decode time (two B-frames earlier)
    // to the last frame, a few frames past 6 s.
    let kept = copied.kept(step.range);
    assert!((1_900_000..=2_000_000).contains(&kept.start_us), "{kept:?}");
    assert!((6_000_000..=6_200_000).contains(&kept.end_us), "{kept:?}");

    // An exact cut re-encodes the range asked.
    let exact = ExportKind::Encode(EncodeSettings::new(
        VideoRate::Quality { crf: 23 },
        None,
        128_000,
    ));
    let output = dir.path().join("exact");
    let range = edit.trim;
    let encoded = run(
        &exporter,
        &source,
        &output,
        dir.path(),
        range,
        exact,
        plan.max_bytes,
    )
    .unwrap();
    assert!(
        encoded.duration_us.abs_diff(3_500_000) < 70_000,
        "{encoded:?}"
    );

    // Two passes under a ceiling, at a lower resolution.
    let fit = ExportKind::Encode(EncodeSettings::new(
        VideoRate::TwoPass { bps: 300_000 },
        Some(240),
        64_000,
    ));
    let output = dir.path().join("fit");
    // 300 + 64 kbit/s for 10 s is about 455 KB: a ceiling above it, as the planner sets.
    let max = 560_000;
    run(&exporter, &source, &output, dir.path(), None, fit, max).unwrap();
    let size = std::fs::metadata(&output).unwrap().len();
    assert!(size <= max, "{size}");
    let fitted = exporter.probe(&output, &ExportStop::never());
    // A new file, probed afresh: 240 lines high, aspect kept.
    let video = fitted.unwrap().video.unwrap();
    // Its shape kept: 426 coded columns, a sample aspect making 426⅔.
    assert_eq!(video.display_height, 240);
    assert!((426..=427).contains(&video.display_width), "{video:?}");
}

#[test]
#[ignore = "requires installed FFmpeg, ffprobe and libx264"]
fn media_export_bounds_pass_logs_and_output_and_can_retry() {
    let exporter = FfmpegExporter::default();
    assert!(exporter.capabilities().encode, "requires real libx264");
    let dir = tempfile::tempdir().unwrap();
    let source = clip(dir.path(), "source.mp4", 3, &[]);
    let scratch = dir.path().join("work");
    std::fs::create_dir(&scratch).unwrap();
    let output = dir.path().join("result");
    let fit = ExportKind::Encode(EncodeSettings::new(
        VideoRate::TwoPass { bps: 300_000 },
        Some(240),
        64_000,
    ));
    let mut job = ExportJob::new(&source, &output, &scratch, None, fit, 560_000);
    job.max_work_bytes = 8192;
    let run = |job: &ExportJob<'_>| {
        exporter.export(job, &ExportStop::never(), &ExportProgress::unwatched())
    };
    assert_eq!(
        run(&job),
        Err(ExportFailure::Io(std::io::ErrorKind::QuotaExceeded))
    );
    assert!(!output.exists(), "pass two never started");
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0);

    job.max_work_bytes = papo_sdk::MAX_EXPORT_WORK_BYTES;
    run(&job).unwrap();
    assert!(std::fs::metadata(&output).unwrap().len() <= job.max_bytes);
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0);
    std::fs::remove_file(&output).unwrap();

    job.kind = ExportKind::Remux;
    job.max_bytes = 8192;
    assert_eq!(run(&job), Err(ExportFailure::OverLimit));
    assert!(std::fs::metadata(&output).unwrap().len() <= job.max_bytes);
}

#[test]
#[ignore = "runs the system's FFmpeg"]
fn media_export_cuts_an_m4a_on_its_frames_without_hiding_samples() {
    let Some(exporter) = exporter() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("voice.m4a");
    let status = Command::new("/usr/bin/ffmpeg")
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "sine=f=330:sample_rate=48000:d=6"])
        .args(["-c:a", "aac", "-b:a", "96k"])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&source).unwrap();
    let grid = papo_sdk::inspect_media_bytes(&bytes)
        .unwrap()
        .and_then(|info| info.trimming)
        .unwrap();
    let kept = grid
        .snap(TrimRange {
            start_us: 1_000_000,
            end_us: 3_000_000,
        })
        .unwrap();
    let output = dir.path().join("cut");
    let cut = run(
        &exporter,
        &source,
        &output,
        dir.path(),
        Some(kept),
        ExportKind::Remux,
        1 << 30,
    )
    .unwrap();
    assert!(
        cut.duration_us.abs_diff(kept.end_us - kept.start_us) < 25_000,
        "{cut:?}"
    );
    let trimmed = papo_sdk::inspect_media_bytes(&std::fs::read(&output).unwrap())
        .unwrap()
        .and_then(|info| info.trimming)
        .unwrap();
    // Frame-aligned: the copy needs no edit list to hide part of a frame.
    assert!(trimmed.duration_us().abs_diff(kept.end_us - kept.start_us) < 25_000);
    // Still an M4A: a server reads the brand, and an `isom` one would make it a video.
    let head = std::fs::read(&output).unwrap();
    assert_eq!(head.get(8..12), Some(b"M4A ".as_slice()));
}

#[test]
#[ignore = "runs the system's FFmpeg"]
fn media_export_stops_a_running_encode() {
    if exporter().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let source = clip(dir.path(), "long.mp4", 60, &[]);
    let (job_stop, stop) = ExportStop::pair();
    let output = dir.path().join("stopped");
    let started = std::time::Instant::now();
    let handle = std::thread::spawn(move || {
        let exporter = FfmpegExporter::default();
        let kind = ExportKind::Encode(EncodeSettings::new(
            VideoRate::Quality { crf: 18 },
            None,
            128_000,
        ));
        let job = ExportJob::new(&source, &output, &source, None, kind, 1 << 30);
        exporter.export(&job, &job_stop, &ExportProgress::unwatched())
    });
    std::thread::sleep(std::time::Duration::from_millis(800));
    stop();
    let result = handle.join().unwrap();
    assert_eq!(result, Err(ExportFailure::Stopped));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
#[ignore = "runs the system's FFmpeg on PAPO_EXPORT_CORPUS"]
#[expect(
    clippy::print_stderr,
    reason = "the corpus pass reports what each file came to"
)]
fn media_export_probes_and_copy_cuts_the_corpus() {
    let Some(exporter) = exporter() else {
        return;
    };
    let Some(corpus) = std::env::var_os("PAPO_EXPORT_CORPUS") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    for (index, source) in std::env::split_paths(&corpus).enumerate() {
        let started = std::time::Instant::now();
        let facts = exporter.probe(&source, &ExportStop::never()).unwrap();
        let middle = facts.duration_us / 2;
        let edit = papo_sdk::AttachmentEdit {
            trim: Some(TrimRange {
                start_us: middle,
                end_us: (middle + 3_000_000).min(facts.duration_us),
            }),
            ..papo_sdk::AttachmentEdit::default()
        };
        let plan = video_plan::plan(&facts, &edit, exporter.capabilities()).unwrap();
        let output = dir.path().join(format!("cut-{index}"));
        let step = plan.steps[0];
        let cut = run(
            &exporter,
            &source,
            &output,
            dir.path(),
            step.range,
            step.kind,
            plan.max_bytes,
        );
        eprintln!(
            "corpus file {index}: {:?} keyframes {} → {cut:?} in {:?}",
            facts.video.map(|video| (
                video.display_width,
                video.display_height,
                video.rotation_degrees
            )),
            facts.keyframes_us.len(),
            started.elapsed()
        );
        assert!(cut.is_ok(), "corpus file {index}: {cut:?}");
    }
}

#[test]
#[ignore = "runs the system's FFmpeg"]
fn media_export_drops_frames_to_a_cap_keeping_length_and_sound() {
    let Some(exporter) = exporter() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("sixty.mp4");
    let status = Command::new("/usr/bin/ffmpeg")
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=s=640x360:r=60:d=4"])
        .args(["-f", "lavfi", "-i", "sine=f=440:d=4"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success());
    let facts = exporter.probe(&source, &ExportStop::never()).unwrap();
    let cap = video_plan::frame_rate_cap(&facts).unwrap();
    assert_eq!((cap.rate.numerator, cap.rate.denominator), (60, 2));
    let settings = EncodeSettings::new(VideoRate::Quality { crf: 23 }, None, 128_000).at_most(cap);
    let output = dir.path().join("thirty");
    let encoded = run(
        &exporter,
        &source,
        &output,
        dir.path(),
        None,
        ExportKind::Encode(settings),
        1 << 30,
    )
    .unwrap();
    assert!(
        encoded.duration_us.abs_diff(4_000_000) < 50_000,
        "{encoded:?}"
    );
    let sent = exporter.probe(&output, &ExportStop::never()).unwrap();
    let rate = sent.video.and_then(|video| video.frame_rate).unwrap();
    // 120 frames: the average reads a hair over 30 as the last keeps its 1/60 s.
    assert!((29_500..=30_500).contains(&rate.millihertz()), "{rate:?}");
    assert_eq!(sent.audio.len(), 1, "the sound kept");
}
