//! Reading a source's facts from `ffprobe`: its JSON for the streams and the container, and its
//! packet list for the keyframes, both mapped onto the SDK's typed [`MediaFacts`].
//!
//! The stream reading (the real video stream rather than attached cover art, displayed size
//! from the sample and display aspect ratios and the rotation side data, rational frame rates
//! that refuse zero and negatives) is ported from Vidcord (<https://github.com/cyroz1/vidcord>,
//! revision `347b5ec8df62566f8f4321dcad9f2378abda9b9d`, `src-tauri/src/ffmpeg.rs`
//! `parse_video_probe` and `parse_lossless_keyframe_output`), MIT licence, copyright (c) 2026
//! cyroz1; the licence is `LICENSE-vidcord-MIT.txt` beside this file. Changed in the port: typed
//! facts instead of a JSON value; bit depth, chroma, HDR transfer and every audio stream read
//! for the planner; streams a re-encode drops counted; keyframes from the packet list's `K`
//! flag (no decoding) on the same timeline as the duration, bounded.

use papo_sdk::{
    AudioCoding, AudioFacts, Chroma, FrameRate, MAX_KEYFRAMES, MediaFacts, ProbedContainer,
    VideoCoding, VideoFacts,
};
use serde_json::Value;

const MICROS_PER_SECOND: f64 = 1_000_000.0;

/// Why `ffprobe`'s output could not be read as facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProbeError {
    /// Not JSON, or not the shape asked for.
    Unreadable,
    /// No duration: a stream that can't be cut.
    NoDuration,
    /// More keyframes than the SDK takes.
    TooManyKeyframes,
}

/// What the JSON probe read, before the keyframes.
pub(super) struct Probed {
    pub(super) facts: MediaFacts,
    /// The selected video stream's index, for its keyframe scan.
    pub(super) video_index: Option<u64>,
    /// The container's start time, which keyframe times are measured from.
    pub(super) start_seconds: f64,
}

/// Reads `ffprobe -print_format json`'s output for a source of `size_bytes`.
pub(super) fn parse(stdout: &[u8], size_bytes: u64) -> Result<Probed, ProbeError> {
    let data: Value = serde_json::from_slice(stdout).map_err(|_| ProbeError::Unreadable)?;
    let format = &data["format"];
    let duration = number(&format["duration"])
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        .ok_or(ProbeError::NoDuration)?;
    let start_seconds = number(&format["start_time"])
        .filter(|seconds| seconds.is_finite())
        .unwrap_or(0.0);
    let container = container(format["format_name"].as_str().unwrap_or_default());
    let streams = data["streams"].as_array().ok_or(ProbeError::Unreadable)?;
    let mut facts = MediaFacts::new(container, micros(duration), size_bytes);

    // An attached cover image is itself a video stream (MJPEG or PNG); prefer the first real
    // one, as the donor does.
    let is_cover = |stream: &Value| stream["disposition"]["attached_pic"].as_i64() == Some(1);
    let is_video = |stream: &Value| stream["codec_type"].as_str() == Some("video");
    let video = streams
        .iter()
        .find(|stream| is_video(stream) && !is_cover(stream));
    let video_index = video.and_then(|stream| stream["index"].as_u64());
    facts.video = video.map(video_facts);
    facts.audio = streams
        .iter()
        .filter(|stream| stream["codec_type"].as_str() == Some("audio"))
        .map(audio_facts)
        .collect();
    let dropped = streams.iter().filter(|stream| {
        let other_type = matches!(
            stream["codec_type"].as_str(),
            Some("subtitle" | "data" | "attachment")
        );
        let second_video =
            is_video(stream) && !is_cover(stream) && stream["index"].as_u64() != video_index;
        other_type || second_video
    });
    facts.other_streams = u16::try_from(dropped.count()).unwrap_or(u16::MAX);
    Ok(Probed {
        facts,
        video_index,
        start_seconds,
    })
}

/// Reads the packet list (`-show_entries packet=pts_time,flags -of csv=p=0`) into keyframe
/// times, in microseconds from `start_seconds`, ascending and without duplicates. A malformed
/// line is skipped, never fatal on its own.
pub(super) fn keyframes(stdout: &[u8], start_seconds: f64) -> Result<Vec<u64>, ProbeError> {
    let mut times: Vec<u64> = Vec::new();
    let mut skipped = 0_usize;
    for line in stdout.split(|byte| *byte == b'\n') {
        let Ok(line) = std::str::from_utf8(line) else {
            skipped += 1;
            continue;
        };
        let mut fields = line.trim().split(',');
        let (Some(time), Some(flags)) = (fields.next(), fields.next()) else {
            continue;
        };
        // A keyframe a player shows: not one an edit list discards (`D`), nor before the start.
        if !flags.starts_with('K') || flags.contains('D') {
            continue;
        }
        match time.trim().parse::<f64>() {
            Ok(seconds) if seconds.is_finite() && seconds >= start_seconds.min(0.0) => {
                times.push(micros((seconds - start_seconds).max(0.0)));
                if times.len() > MAX_KEYFRAMES {
                    return Err(ProbeError::TooManyKeyframes);
                }
            }
            _ => skipped += 1,
        }
    }
    if skipped > 0 {
        log::debug!("a keyframe scan skipped {skipped} malformed packet lines");
    }
    times.sort_unstable();
    times.dedup();
    Ok(times)
}

fn video_facts(stream: &Value) -> VideoFacts {
    let codec = match stream["codec_name"].as_str() {
        Some("h264") => VideoCoding::H264,
        Some("hevc") => VideoCoding::Hevc,
        Some("vp8") => VideoCoding::Vp8,
        Some("vp9") => VideoCoding::Vp9,
        Some("av1") => VideoCoding::Av1,
        _ => VideoCoding::Other,
    };
    let width = dimension(&stream["width"]);
    let height = dimension(&stream["height"]);
    let mut video = VideoFacts::new(codec, width, height);
    let mut shown_width = f64::from(width);
    let mut shown_height = f64::from(height);
    if let Some((numerator, denominator)) = stream["sample_aspect_ratio"].as_str().and_then(ratio) {
        shown_width *= numerator / denominator;
    }
    if let Some((numerator, denominator)) = stream["display_aspect_ratio"].as_str().and_then(ratio)
    {
        let aspect = numerator / denominator;
        if aspect > 0.0 && shown_width > 0.0 {
            shown_height = shown_width / aspect;
        }
    }
    let rotation = rotation(stream);
    if rotation == 90 || rotation == 270 {
        std::mem::swap(&mut shown_width, &mut shown_height);
    }
    video.display_width = rounded(shown_width);
    video.display_height = rounded(shown_height);
    video.rotation_degrees = rotation;
    let average = stream["avg_frame_rate"].as_str().and_then(frame_rate);
    let real = stream["r_frame_rate"].as_str().and_then(frame_rate);
    video.frame_rate = average.or(real);
    // A stated base rate that the average misses means frames come unevenly.
    video.variable_frame_rate = match (average, real) {
        (Some(average), Some(real)) => average.millihertz().abs_diff(real.millihertz()) > 50,
        _ => false,
    };
    let pixels = stream["pix_fmt"].as_str().unwrap_or_default();
    video.bit_depth = bit_depth(stream, pixels);
    video.chroma = chroma(pixels);
    video.hdr = matches!(
        stream["color_transfer"].as_str(),
        Some("smpte2084" | "arib-std-b67")
    );
    video.bitrate_bps = integer(&stream["bit_rate"]);
    video
}

fn audio_facts(stream: &Value) -> AudioFacts {
    let codec = match stream["codec_name"].as_str() {
        Some("aac") => AudioCoding::Aac,
        Some("opus") => AudioCoding::Opus,
        Some("mp3") => AudioCoding::Mp3,
        Some("vorbis") => AudioCoding::Vorbis,
        Some("flac") => AudioCoding::Flac,
        Some(name) if name.starts_with("pcm_") => AudioCoding::Pcm,
        _ => AudioCoding::Other,
    };
    let channels = stream["channels"]
        .as_u64()
        .and_then(|channels| u16::try_from(channels).ok())
        .unwrap_or(1);
    let sample_rate = integer(&stream["sample_rate"])
        .and_then(|rate| u32::try_from(rate).ok())
        .unwrap_or(0);
    let mut audio = AudioFacts::new(codec, channels, sample_rate);
    audio.bitrate_bps = integer(&stream["bit_rate"]);
    audio
}

fn container(format_name: &str) -> ProbedContainer {
    let names: Vec<&str> = format_name.split(',').map(str::trim).collect();
    if names
        .iter()
        .any(|name| matches!(*name, "mov" | "mp4" | "m4a" | "3gp"))
    {
        ProbedContainer::Mp4
    } else if names
        .iter()
        .any(|name| matches!(*name, "matroska" | "webm"))
    {
        ProbedContainer::Matroska
    } else {
        ProbedContainer::Other
    }
}

/// The clockwise turn from the display matrix side data, normalised to 0, 90, 180 or 270.
fn rotation(stream: &Value) -> u16 {
    let degrees = stream["side_data_list"]
        .as_array()
        .and_then(|items| {
            items.iter().find_map(|item| {
                item["rotation"]
                    .as_i64()
                    .or_else(|| item["rotation"].as_str()?.parse::<i64>().ok())
            })
        })
        .unwrap_or(0);
    // FFmpeg reports the display matrix's angle counter-clockwise; the facts say the clockwise
    // turn, snapped to a quarter.
    let counter_clockwise = (degrees.rem_euclid(360) + 45) / 90 * 90 % 360;
    u16::try_from((360 - counter_clockwise) % 360).unwrap_or(0)
}

fn bit_depth(stream: &Value, pixels: &str) -> u8 {
    if let Some(bits) =
        integer(&stream["bits_per_raw_sample"]).and_then(|bits| u8::try_from(bits).ok())
        && bits > 0
    {
        return bits;
    }
    if pixels.contains("p16") || pixels.contains("p12") {
        12
    } else if pixels.contains("p10") || pixels.contains("p010") {
        10
    } else {
        8
    }
}

fn chroma(pixels: &str) -> Chroma {
    if pixels.starts_with("yuv420")
        || pixels.starts_with("yuvj420")
        || pixels.starts_with("nv12")
        || pixels.starts_with("p010")
    {
        Chroma::Yuv420
    } else if pixels.starts_with("yuv422") || pixels.starts_with("yuvj422") {
        Chroma::Yuv422
    } else if pixels.starts_with("yuv444")
        || pixels.starts_with("yuvj444")
        || pixels.starts_with("gbr")
        || pixels.starts_with("rgb")
        || pixels.starts_with("bgr")
    {
        Chroma::Yuv444
    } else {
        Chroma::Other
    }
}

/// `"30000/1001"` as a frame rate; `None` for zero, negatives or nonsense.
fn frame_rate(text: &str) -> Option<FrameRate> {
    let (numerator, denominator) = text.split_once('/')?;
    FrameRate::new(
        numerator.trim().parse().ok()?,
        denominator.trim().parse().ok()?,
    )
}

/// `"16:9"` as a ratio of positive numbers.
fn ratio(text: &str) -> Option<(f64, f64)> {
    let (numerator, denominator) = text.split_once(':')?;
    let numerator: f64 = numerator.trim().parse().ok()?;
    let denominator: f64 = denominator.trim().parse().ok()?;
    (numerator > 0.0 && denominator > 0.0 && numerator.is_finite() && denominator.is_finite())
        .then_some((numerator, denominator))
}

/// A JSON number, or a number in a string as `ffprobe` writes most of them.
fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())
}

fn integer(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.trim().parse().ok())
}

fn dimension(value: &Value) -> u32 {
    value
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(0)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to a finite, non-negative value within u32 first"
)]
fn rounded(value: f64) -> u32 {
    value.round().clamp(1.0, f64::from(u32::MAX)) as u32
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to a finite, non-negative value within u64 first"
)]
fn micros(seconds: f64) -> u64 {
    (seconds * MICROS_PER_SECOND)
        .round()
        .clamp(0.0, 18_000_000_000_000_000_000.0) as u64
}

#[cfg(test)]
mod tests;
