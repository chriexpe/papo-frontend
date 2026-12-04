//! Snapping on the grids the trimmers report, and each trimmer on files made by real encoders:
//! the cut file is well-formed, as long as the snapped range, keeps its metadata, and cleans.

use super::*;
use crate::av_containers::{Check, clean, inspect, verify};
use std::io::Cursor;

const SECRET: &[u8] = b"GPS-SECRET-48.8584N";

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/av_containers/testdata")
        .join(name);
    std::fs::read(path).unwrap()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn grid_of(bytes: &[u8]) -> (MediaContainer, TrimGrid) {
    let info = inspect(&mut Cursor::new(bytes.to_vec())).unwrap().unwrap();
    (info.container, info.trimming.expect("trimmable"))
}

/// Trims `bytes` to `range` and checks the result against the snapped range.
fn trimmed(bytes: &[u8], range: TrimRange) -> Vec<u8> {
    let (container, grid) = grid_of(bytes);
    let snapped = grid.snap(range).unwrap();
    let mut out = Vec::new();
    trim(container, &mut Cursor::new(bytes.to_vec()), &mut out, range).unwrap();
    let mut cut = Cursor::new(out.clone());
    assert_eq!(verify(container, &mut cut, Check::Structure), Ok(()));
    let (_, kept) = grid_of(&out);
    assert!(
        kept.duration_us()
            .abs_diff(snapped.end_us - snapped.start_us)
            <= 1,
        "the file plays the snapped range"
    );
    out
}

/// A voice message: 48 kHz Opus, 20 ms frames, 312 samples of pre-skip, 9.4 s.
fn opus() -> TrimGrid {
    TrimGrid::new(48_000, 451_200, 960, 312).unwrap()
}

fn range(start_us: u64, end_us: u64) -> TrimRange {
    TrimRange { start_us, end_us }
}

#[test]
fn a_cut_keeps_the_whole_frames_it_touches() {
    let grid = opus();
    // Boundaries at 960k − 312 samples: 13.5 ms, 33.5 ms, …
    let (start, end) = grid.samples(range(1_200_000, 7_800_000)).unwrap();
    assert_eq!((start + 312) % 960, 0);
    assert_eq!((end + 312) % 960, 0);
    assert!(start <= 57_600 && 57_600 - start < 960);
    assert!(end >= 374_400 && end - 374_400 < 960);
}

#[test]
fn a_snapped_range_snaps_to_itself() {
    let grid = opus();
    let snapped = grid.snap(range(1_234_567, 7_654_321)).unwrap();
    assert_eq!(grid.snap(snapped), Some(snapped));
    let wav = TrimGrid::new(44_100, 441_000, 1, 0).unwrap();
    let snapped = wav.snap(range(333, 9_999_999)).unwrap();
    assert_eq!(wav.snap(snapped), Some(snapped));
    assert_eq!(snapped.end_us, wav.duration_us());
}

#[test]
fn the_ends_of_the_file_stay_its_ends() {
    let grid = opus();
    assert_eq!(
        grid.samples(range(0, u64::MAX)),
        Some((0, grid.total_samples()))
    );
    // Inside the first (partly hidden) frame, the start goes back to the file's start.
    assert_eq!(
        grid.samples(range(10_000, 5_000_000)).map(|kept| kept.0),
        Some(0)
    );
}

#[test]
fn nothing_kept_is_no_range() {
    let grid = opus();
    assert_eq!(grid.snap(range(5_000_000, 5_000_000)), None);
    assert_eq!(grid.snap(range(20_000_000, 30_000_000)), None);
}

#[test]
fn a_recording_is_cut_between_packets_and_keeps_its_tags() {
    let source = fixture("opus-tagged.ogg");
    let (_, grid) = grid_of(&source);
    assert_eq!(grid.frame_us(), 20_000);
    // The last granule less the pre-skip (RFC 7845); `ffprobe` counts the pre-skip too.
    assert_eq!(grid.duration_us(), 480_000);
    let middle = trimmed(&source, range(100_000, 300_000));
    assert!(
        contains(&middle, SECRET),
        "trimming alone keeps the metadata"
    );
    let head = trimmed(&source, range(0, 250_000));
    let tail = trimmed(&source, range(250_000, u64::MAX));
    assert!(head.len() < source.len() && tail.len() < source.len());
    trimmed(&fixture("recorder-opus.ogg"), range(40_000, 400_000));
}

#[test]
fn wav_is_cut_between_samples() {
    let source = fixture("tagged.wav");
    let (_, grid) = grid_of(&source);
    assert_eq!(grid.duration_us(), 100_000);
    let cut = trimmed(&source, range(25_000, 75_000));
    assert!(contains(&cut, SECRET));
    // 8 kHz mono 16-bit: 400 samples of 2 bytes, everything else as it was.
    assert_eq!(source.len() - cut.len(), 800 * 2 - 800);
}

#[test]
fn flac_is_cut_between_frames() {
    let source = fixture("trim.flac");
    let (_, grid) = grid_of(&source);
    assert_eq!(grid.frame_us(), 64_000);
    let cut = trimmed(&source, range(70_000, 200_000));
    assert!(contains(&cut, SECRET));
}

#[test]
fn a_trimmed_file_cleans_to_the_keep_list() {
    for (name, container) in [
        ("opus-tagged.ogg", MediaContainer::Ogg),
        ("tagged.wav", MediaContainer::Wav),
        ("trim.flac", MediaContainer::Flac),
    ] {
        let cut = trimmed(&fixture(name), range(20_000, 90_000));
        let mut cleaned = Vec::new();
        clean(container, &mut Cursor::new(cut), &mut cleaned).unwrap();
        assert_eq!(
            verify(container, &mut Cursor::new(cleaned.clone()), Check::Privacy),
            Ok(()),
            "{name}"
        );
        assert!(!contains(&cleaned, SECRET), "{name}");
    }
}

#[test]
fn files_without_a_grid_are_not_trimmed() {
    for name in ["tagged.mp3", "vorbis-tagged.ogg", "flac-tagged.oga"] {
        let source = fixture(name);
        let info = inspect(&mut Cursor::new(source.clone())).unwrap().unwrap();
        assert_eq!(info.trimming, None, "{name}");
        let mut out = Vec::new();
        assert_eq!(
            trim(
                info.container,
                &mut Cursor::new(source),
                &mut out,
                range(0, 50_000)
            ),
            Err(AvError::Unsupported(UnsupportedMedia::Trim)),
            "{name}"
        );
    }
}

#[test]
fn a_start_never_moves_forward() {
    // 44.1 kHz FLAC in 4096-sample frames: sample times are not whole microseconds.
    let flac = TrimGrid::new(44_100, 441_000, 4096, 0).unwrap();
    let last = flac.duration_us() - 1;
    let kept = flac.snap(range(last, u64::MAX)).unwrap();
    assert!(kept.start_us <= last && kept.end_us == flac.duration_us());
    let opus = opus();
    // 13.49 ms is inside the first frame (it ends at 13.5 ms).
    assert_eq!(opus.snap(range(13_490, 1_000_000)).unwrap().start_us, 0);
    let wav = TrimGrid::new(8_000, 8_000, 1, 0).unwrap();
    assert_eq!(wav.snap(range(100, 500_000)).unwrap().start_us, 0);
    for start in [92_879, 185_759, 1_234_567] {
        let snapped = flac.snap(range(start, 9_000_000)).unwrap();
        assert!(snapped.start_us <= start);
        assert_eq!(flac.snap(snapped), Some(snapped));
    }
}

#[test]
fn a_live_recording_with_a_positive_origin_is_cut_on_its_own_timeline() {
    // `opusenc ! oggmux` fed by a live source whose first buffer came 0.2 s after the clock
    // started: the first page's granule is 9_617 samples above its packets (RFC 7845 §4.5).
    let source = fixture("origin-opus.ogg");
    let (_, grid) = grid_of(&source);
    assert_eq!(grid.frame_us(), 20_000);
    // The origin less the pre-skip: where FFmpeg and GStreamer put the first sample.
    assert_eq!(grid.start_us(), (9_617 - 312) * 1_000_000 / 48_000);
    // The last granule less the origin and the pre-skip: exactly the 1.2 s the source gave.
    assert_eq!(
        grid.duration_us(),
        (67_529 - 9_617 - 312) * 1_000_000 / 48_000
    );
    assert_eq!(grid.duration_us(), 1_200_000);
    for wanted in [
        range(0, 600_000),
        range(300_000, 900_000),
        range(700_000, u64::MAX),
    ] {
        let cut = trimmed(&source, wanted);
        // A cut file starts its own timeline at zero.
        assert_eq!(grid_of(&cut).1.start_us(), 0);
    }
}

#[test]
fn a_recording_with_audio_missing_is_not_cut() {
    // The same chain with a stalled consumer and the call's leaky 80 ms capture queue: pages
    // skip ahead where buffers were dropped, as in a recording that failed to trim.
    let source = fixture("gaps-opus.ogg");
    let info = inspect(&mut Cursor::new(source.clone())).unwrap().unwrap();
    assert_eq!(
        info.trimming, None,
        "a well-formed file, but not one this cuts"
    );
    let mut out = Vec::new();
    assert_eq!(
        trim(
            info.container,
            &mut Cursor::new(source),
            &mut out,
            range(0, 500_000)
        ),
        Err(AvError::Unsupported(UnsupportedMedia::Trim))
    );
}

#[test]
fn a_live_recording_whose_timestamps_wander_is_still_cut() {
    // The same chain with bursty arrival and nothing lost (71_680 samples in): one page 64 ms
    // ahead that the next takes back, and a 14 ms re-anchoring early on.
    let source = fixture("jitter-opus.ogg");
    let (_, grid) = grid_of(&source);
    let captured_us = 71_680 * 1_000_000 / 48_000;
    assert!(
        grid.duration_us().abs_diff(captured_us) < 20_000,
        "{grid:?}"
    );
    trimmed(&source, range(200_000, 1_100_000));
}
