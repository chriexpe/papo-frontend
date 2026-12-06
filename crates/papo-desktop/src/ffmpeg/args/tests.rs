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
    let cap = papo_sdk::FrameCap::new(papo_sdk::FrameRate::new(60_000, 2002).unwrap(), 25_025);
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
    // 1½ frames of 59.94: every other frame is kept, never two dropped in a row.
    assert!(
        joined.contains(
            "-vf select='isnan(prev_selected_t)+gte(t-prev_selected_t\\,0.025025)',scale=-2:1080"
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
    let settings = EncodeSettings::new(VideoRate::TwoPass { bps: 1_200_000 }, Some(720), 128_000);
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
