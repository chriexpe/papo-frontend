//! Automatic sizes on the corpus's shapes: a compaction tried once at a constant quality and
//! kept only under four fifths of the part's bytes, falling back to what the part would be
//! without it; never a lower resolution, and never on what a re-encode can't keep.

use super::tests::{MIB, both, phone, replay, trim};
use super::*;
use crate::{AudioCoding, FrameRate, FrameRateChoice, VideoCoding};

fn automatic(edit: AttachmentEdit, only_if_large: bool) -> AttachmentEdit {
    AttachmentEdit {
        size: SizeChoice::Automatic {
            only_if_large,
            max_bytes: MAX_ATTACHMENT_BYTES,
        },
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
    let part = proportional_bytes(&phone(), edit.trim);
    assert!(part < phone().size_bytes / 3);
    assert_eq!(plan.compaction, Some(part - part / 5));
    // "Up to" covers the fallback, which starts at an earlier keyframe.
    assert!(plan.expected.bytes > part);
}

#[test]
fn an_exact_cut_keeps_a_compaction_no_larger_than_its_part() {
    let edit = AttachmentEdit {
        cut: TrimCut::Exact,
        ..automatic(trim(4_300_000, 9_000_000), true)
    };
    let plan = plan(&phone(), &edit, both()).unwrap();
    // Its fallback is a visually lossless re-encode, larger still: no fifth to save first.
    assert_eq!(
        plan.compaction,
        Some(proportional_bytes(&phone(), edit.trim))
    );
    assert!(matches!(
        plan.steps[1].kind,
        ExportKind::Encode(EncodeSettings {
            video: VideoRate::Quality { crf: 18 },
            ..
        })
    ));
}

#[test]
fn an_automatic_size_never_refuses_what_would_go_as_it_is() {
    let untrimmed = automatic(AttachmentEdit::default(), true);
    let no_tools = ExportCapabilities::new(false, false);
    assert_eq!(
        plan(&phone(), &untrimmed, no_tools).map(|plan| plan.steps),
        Ok(vec![])
    );
    let mut audio_only = phone();
    audio_only.video = None;
    assert_eq!(
        plan(&audio_only, &untrimmed, both()).map(|plan| plan.steps),
        Ok(vec![])
    );
    let mut hdr = phone();
    if let Some(video) = hdr.video.as_mut() {
        video.hdr = true;
    }
    let by_hand = automatic(AttachmentEdit::default(), false);
    assert_eq!(
        plan(&hdr, &by_hand, both()).map(|plan| plan.steps),
        Ok(vec![])
    );
    // A trim it can't do is still refused, as without the size.
    let trimmed = automatic(trim(4_300_000, 9_000_000), true);
    assert_eq!(
        plan(&phone(), &trimmed, no_tools),
        Err(ExportRefusal::NoTools)
    );
}

#[test]
fn a_picture_just_under_a_resolution_is_judged_as_that_resolution() {
    let mut nearly = phone();
    if let Some(video) = nearly.video.as_mut() {
        (video.display_width, video.display_height) = (1918, 1079);
        video.frame_rate = FrameRate::new(30, 1);
        video.bitrate_bps = Some(6_000_000);
    }
    assert!(automatic::is_large(&nearly, None), "over 1080p's 5 Mbit/s");
}

#[test]
fn an_untrimmed_video_falls_back_to_the_original_as_it_is() {
    let plan = plan(
        &replay(),
        &automatic(AttachmentEdit::default(), true),
        both(),
    )
    .unwrap();
    assert_eq!(plan.steps.len(), 1, "only the compaction");
    assert!(is_compaction(&plan.steps[0]));
    // 295 MiB can't go as it is: sendable is what is worth it, and nothing falls back.
    assert_eq!(plan.compaction, Some(MAX_ATTACHMENT_BYTES));
    let mut small = replay();
    small.size_bytes = 60 * MIB;
    let plan = plan_of(&small, automatic(AttachmentEdit::default(), true));
    assert_eq!(
        plan.compaction,
        Some(60 * MIB - 60 * MIB / 5),
        "a fifth saved"
    );
}

fn plan_of(facts: &MediaFacts, edit: AttachmentEdit) -> ExportPlan {
    plan(facts, &edit, both()).unwrap()
}

#[test]
fn an_automatic_size_is_held_to_what_the_message_has_left() {
    let mut edit = automatic(AttachmentEdit::default(), true);
    edit.size = SizeChoice::Automatic {
        only_if_large: true,
        max_bytes: 10 * MIB,
    };
    // A 20.6 MB clip and 10 MiB left: it must come under the room, with nothing to fall
    // back to.
    let plan = plan_of(&phone(), edit);
    assert_eq!(plan.compaction, Some(10 * MIB));
    assert_eq!(plan.steps.len(), 1);
    assert_eq!(plan.max_bytes, 10 * MIB);
}

#[test]
fn high_frame_rates_are_capped_in_their_own_cadence_and_nothing_is_added() {
    let cap = |numerator, denominator, variable| {
        let mut facts = phone();
        if let Some(video) = facts.video.as_mut() {
            video.frame_rate = FrameRate::new(numerator, denominator);
            video.variable_frame_rate = variable;
        }
        frame_rate_cap(&facts).map(|cap| (cap.rate.numerator, cap.rate.denominator))
    };
    assert_eq!(cap(60, 1, false), Some((60, 2)));
    assert_eq!(
        cap(60_000, 1001, false),
        Some((60_000, 2002)),
        "59.94 → 29.97"
    );
    assert_eq!(cap(50, 1, false), Some((50, 2)));
    assert_eq!(cap(48, 1, false), Some((48, 2)));
    assert_eq!(cap(120, 1, false), Some((120, 4)));
    assert_eq!(
        cap(299_937_500, 4_998_959, true),
        Some((30, 1)),
        "a variable rate"
    );
    assert_eq!(cap(30, 1, false), None);
    assert_eq!(cap(30_000, 1001, false), None);
    assert_eq!(cap(25, 1, false), None);
    assert_eq!(cap(24, 1, true), None, "never more frames");
    // A recording's measured average is read as the rate it is.
    assert_eq!(
        cap(299_937_500, 4_998_959, false),
        Some((60, 2)),
        "59.997 → 30"
    );
    // Halving 35 or 40 costs more motion than it saves: they keep their rate.
    assert_eq!(cap(35, 1, false), None);
    assert_eq!(cap(40, 1, false), None);
    assert_eq!(cap(144, 1, false), Some((144, 5)), "28.8");
}

#[test]
fn a_cap_keeps_frames_half_a_source_frame_short_of_its_drop_pattern() {
    let gap = |numerator, denominator, variable| {
        let mut facts = phone();
        if let Some(video) = facts.video.as_mut() {
            video.frame_rate = FrameRate::new(numerator, denominator);
            video.variable_frame_rate = variable;
        }
        frame_rate_cap(&facts).map(|cap| cap.min_gap_us)
    };
    // 60 → 30: frames 33.3 ms apart are kept from 25 ms, so one a millisecond early still is.
    assert_eq!(gap(60, 1, false), Some(25_000));
    assert_eq!(gap(60_000, 1001, false), Some(25_025));
    assert_eq!(gap(144, 1, false), Some(31_250), "4½ frames of 144");
    assert_eq!(
        gap(60, 1, true),
        Some(32_667),
        "a variable rate: just under 1/30 s"
    );
}

fn smaller(edit: AttachmentEdit, max_bytes: u64) -> AttachmentEdit {
    AttachmentEdit {
        size: SizeChoice::Smaller { max_bytes },
        ..edit
    }
}

#[test]
fn a_smaller_file_lowers_the_frame_rate_first_then_fits_at_any_resolution() {
    // The game replay: 1440p60, 295 MiB, into 50 MiB.
    let plan = plan_of(&replay(), smaller(AttachmentEdit::default(), 50 * MIB));
    assert_eq!(plan.steps.len(), 2);
    assert_eq!(plan.compacting_steps, 2, "both make it smaller");
    let ExportKind::Encode(first) = plan.steps[0].kind else {
        panic!("{plan:?}");
    };
    assert_eq!(first.video, VideoRate::Quality { crf: 24 });
    assert_eq!(first.short_side, None, "its own resolution first");
    assert_eq!(first.frame_rate.map(|cap| cap.rate), FrameRate::new(30, 1));
    let ExportKind::Encode(fit) = plan.steps[1].kind else {
        panic!("{plan:?}");
    };
    assert!(matches!(fit.video, VideoRate::TwoPass { .. }));
    assert_eq!(fit.frame_rate.map(|cap| cap.rate), FrameRate::new(30, 1));
    // No consent asked: choosing a smaller file is it.
    assert!(fit.short_side.is_some_and(|side| side < 1440), "{fit:?}");
    assert_eq!(plan.compaction, Some(50 * MIB));
}

#[test]
fn a_smaller_file_that_already_fits_keeps_the_original_unless_it_saves_a_fifth() {
    let plan = plan_of(&phone(), smaller(AttachmentEdit::default(), 100 * MIB));
    assert_eq!(
        plan.steps.len(),
        1,
        "the compaction, then the original as it is"
    );
    assert_eq!(plan.compacting_steps, 1);
    let ExportKind::Encode(first) = plan.steps[0].kind else {
        panic!("{plan:?}");
    };
    assert_eq!(first.frame_rate, None, "28 fps stays as it is");
    let part = phone().size_bytes;
    assert_eq!(plan.compaction, Some(part - part / 5));
}

#[test]
fn thirty_frames_a_second_can_keep_a_resolution_sixty_would_lose() {
    // 80 s of 1440p60 into 50 MiB: about 5 Mbit/s of video.
    let mut clip = replay();
    clip.duration_us = 80_000_000;
    clip.size_bytes = 382 * MIB;
    clip.keyframes_us = (0..40).map(|second| second * 2_000_000).collect();
    let fit = |frame_rate| {
        let edit = AttachmentEdit {
            size: SizeChoice::FitTo {
                max_bytes: 50 * MIB,
            },
            frame_rate,
            allow_height: Some(0),
            ..AttachmentEdit::default()
        };
        let plan = plan_of(&clip, edit);
        assert_eq!(plan.steps.len(), 1, "fewer frames: never a copy first");
        match plan.steps[0].kind {
            ExportKind::Encode(settings) => settings.short_side,
            ExportKind::Remux => None,
        }
    };
    let at_60 = fit(FrameRateChoice::Source);
    let at_30 = fit(FrameRateChoice::AtMost30);
    assert!(
        at_30.unwrap_or(1440) > at_60.unwrap_or(1440),
        "{at_30:?} vs {at_60:?}"
    );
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

#[test]
fn a_smaller_files_exact_cut_keeps_any_compaction_under_the_part() {
    let edit = AttachmentEdit {
        cut: TrimCut::Exact,
        ..smaller(trim(4_300_000, 9_000_000), 100 * MIB)
    };
    let plan = plan_of(&phone(), edit);
    assert_eq!(
        plan.compaction,
        Some(proportional_bytes(&phone(), edit.trim))
    );
}

#[test]
fn an_automatic_size_stored_before_its_ceiling_reads_the_attachment_limit() {
    let stored = r#"{"Automatic":{"only_if_large":true}}"#;
    let size: SizeChoice = serde_json::from_str(stored).unwrap();
    assert_eq!(
        size,
        SizeChoice::Automatic {
            only_if_large: true,
            max_bytes: MAX_ATTACHMENT_BYTES,
        }
    );
}
