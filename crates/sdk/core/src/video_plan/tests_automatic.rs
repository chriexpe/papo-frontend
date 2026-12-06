//! Automatic sizes on the corpus's shapes: a compaction tried once at a constant quality and
//! kept only under four fifths of the part's bytes, falling back to what the part would be
//! without it; never a lower resolution, and never on what a re-encode can't keep.

use super::tests::{MIB, both, phone, replay, trim};
use super::*;
use crate::{AudioCoding, VideoCoding};

fn automatic(edit: AttachmentEdit, only_if_large: bool) -> AttachmentEdit {
    AttachmentEdit {
        size: SizeChoice::Automatic { only_if_large },
        ..edit
    }
}

fn is_compaction(step: &ExportStep) -> bool {
    matches!(
        step.kind,
        ExportKind::Encode(EncodeSettings {
            video: VideoRate::Quality { crf: 22 },
            short_side: None,
            ..
        })
    )
}

#[test]
fn a_trimmed_large_video_is_compacted_once_then_falls_back_to_its_lossless_cut() {
    let edit = automatic(trim(4_300_000, 9_000_000), true);
    let plan = plan(&phone(), &edit, both()).unwrap();
    assert_eq!(plan.steps.len(), 2);
    assert!(is_compaction(&plan.steps[0]), "{plan:?}");
    assert_eq!(
        plan.steps[0].range, edit.trim,
        "the compaction cuts exactly"
    );
    assert_eq!(plan.steps[1].kind, ExportKind::Remux);
    assert_eq!(
        plan.steps[1].range.map(|range| range.start_us),
        Some(4_128_178),
        "the fallback is the lossless cut"
    );
    // At most four fifths of the part's own bytes, not of the whole file's.
    let part = plan.expected.bytes;
    assert!(part < phone().size_bytes / 3);
    assert_eq!(plan.compaction, Some(part - part / 5));
}

#[test]
fn an_untrimmed_video_falls_back_to_the_original_as_it_is() {
    let plan = plan(
        &replay(),
        &automatic(AttachmentEdit::default(), true),
        both(),
    )
    .unwrap();
    assert_eq!(
        plan.steps.len(),
        1,
        "only the compaction: then the original"
    );
    assert!(is_compaction(&plan.steps[0]));
    let ceiling = 295 * MIB - 295 * MIB / 5;
    assert_eq!(plan.compaction, Some(ceiling));
}

#[test]
fn a_video_that_is_not_large_is_left_alone_unless_picked_by_hand() {
    let mut lean = phone();
    if let Some(video) = lean.video.as_mut() {
        video.bitrate_bps = Some(2_000_000);
    }
    let untrimmed = AttachmentEdit::default();
    let preference = plan(&lean, &automatic(untrimmed, true), both()).unwrap();
    assert_eq!(preference.steps, [], "the original, untouched");
    assert_eq!(preference.compaction, None);
    let trimmed = plan(&lean, &automatic(trim(4_300_000, 9_000_000), true), both()).unwrap();
    assert_eq!(trimmed.steps.len(), 1);
    assert_eq!(trimmed.steps[0].kind, ExportKind::Remux, "only its trim");
    let by_hand = plan(&lean, &automatic(untrimmed, false), both()).unwrap();
    assert!(
        is_compaction(&by_hand.steps[0]),
        "picked by hand, it is tried"
    );
}

#[test]
fn what_a_reencode_cant_keep_is_never_compacted_and_never_refused() {
    let mut ten_bit = replay();
    if let Some(video) = ten_bit.video.as_mut() {
        video.bit_depth = 10;
    }
    let plan_ = plan(
        &ten_bit,
        &automatic(AttachmentEdit::default(), false),
        both(),
    )
    .unwrap();
    assert_eq!(plan_.steps, []);
    let no_encoder = ExportCapabilities::new(true, false);
    let copy = plan(
        &replay(),
        &automatic(trim(0, 10_000_000), false),
        no_encoder,
    )
    .unwrap();
    assert_eq!(copy.steps.len(), 1);
    assert_eq!(copy.steps[0].kind, ExportKind::Remux);
}

#[test]
fn codecs_that_already_compress_better_need_more_to_count_as_large() {
    let mut h264 = phone();
    if let Some(video) = h264.video.as_mut() {
        video.bitrate_bps = Some(5_000_000);
    }
    assert!(automatic::is_large(&h264, None));
    let mut hevc = h264.clone();
    if let Some(video) = hevc.video.as_mut() {
        video.codec = VideoCoding::Hevc;
    }
    assert!(!automatic::is_large(&hevc, None));
    let mut av1 = h264;
    if let Some(video) = av1.video.as_mut() {
        video.codec = VideoCoding::Av1;
        video.bitrate_bps = Some(7_000_000);
    }
    assert!(!automatic::is_large(&av1, None));
    // Audio alone is never large.
    let mut voice = phone();
    voice.video = None;
    voice.audio[0].codec = AudioCoding::Aac;
    assert!(!automatic::is_large(&voice, None));
}
