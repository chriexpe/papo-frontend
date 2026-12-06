//! The policy on sources shaped like the corpus probed for D7d: a 295 MiB 1440p game replay
//! (H.264, Opus, keyframes every 2 s), a 21 MB Android clip (1440 × 1080 H.264, AAC, keyframes
//! every ~1.03 s) and their awkward relatives (10-bit, 4:2:2, subtitles).

use super::*;
use crate::{Anonymize, AudioCoding, AudioFacts, Chroma, FrameRate, VideoCoding, VideoFacts};
use std::sync::Arc;

pub(super) const MIB: u64 = 1024 * 1024;

pub(super) fn both() -> ExportCapabilities {
    ExportCapabilities::new(true, true)
}

pub(super) fn replay() -> MediaFacts {
    let mut facts = MediaFacts::new(ProbedContainer::Mp4, 120_000_000, 295 * MIB);
    let mut video = VideoFacts::new(VideoCoding::H264, 2560, 1440);
    video.frame_rate = FrameRate::new(60, 1);
    video.variable_frame_rate = true;
    video.bitrate_bps = Some(20_000_000);
    facts.video = Some(video);
    facts.audio = vec![AudioFacts {
        bitrate_bps: Some(128_000),
        ..AudioFacts::new(AudioCoding::Opus, 2, 48_000)
    }];
    facts.keyframes_us = (0..60).map(|second| second * 2_000_000).collect();
    facts
}

pub(super) fn phone() -> MediaFacts {
    let mut facts = MediaFacts::new(ProbedContainer::Mp4, 17_188_856, 21_603_933);
    let mut video = VideoFacts::new(VideoCoding::H264, 1440, 1080);
    video.frame_rate = FrameRate::new(337, 12);
    video.bitrate_bps = Some(9_710_386);
    facts.video = Some(video);
    facts.audio = vec![AudioFacts {
        bitrate_bps: Some(156_002),
        ..AudioFacts::new(AudioCoding::Aac, 2, 48_000)
    }];
    facts.keyframes_us = Arc::from(
        [
            0, 1_032_078, 2_064_144, 3_096_100, 4_128_178, 5_160_178, 6_192_189, 7_224_211,
            8_256_311, 9_288_333, 10_320_311,
        ]
        .as_slice(),
    );
    facts
}

pub(super) fn trim(start_us: u64, end_us: u64) -> AttachmentEdit {
    AttachmentEdit {
        trim: Some(TrimRange { start_us, end_us }),
        ..AttachmentEdit::default()
    }
}

#[test]
fn an_untouched_edit_has_nothing_to_export() {
    assert_eq!(
        plan(&phone(), &AttachmentEdit::default(), both()),
        Err(ExportRefusal::NothingToDo)
    );
}

#[test]
fn a_lossless_trim_starts_at_the_keyframe_before_and_ends_where_asked() {
    let plan = plan(&phone(), &trim(4_000_000, 9_000_000), both()).unwrap();
    let kept = TrimRange {
        start_us: 3_096_100,
        end_us: 9_000_000,
    };
    assert_eq!(
        plan.steps,
        vec![ExportStep {
            range: Some(kept),
            kind: ExportKind::Remux
        }]
    );
    assert_eq!(plan.expected.range, Some(kept));
    assert!(!plan.expected.reencodes);
    assert_eq!(plan.max_bytes, MAX_ATTACHMENT_BYTES);
}

#[test]
fn a_start_on_a_keyframe_stays_there() {
    let plan = plan(&phone(), &trim(4_128_178, 9_000_000), both()).unwrap();
    assert_eq!(
        plan.expected.range.map(|range| range.start_us),
        Some(4_128_178)
    );
}

#[test]
fn an_exact_cut_reencodes_exactly_the_range_asked() {
    let edit = AttachmentEdit {
        cut: TrimCut::Exact,
        ..trim(4_000_000, 9_000_000)
    };
    let plan = plan(&phone(), &edit, both()).unwrap();
    let [step] = plan.steps.as_slice() else {
        panic!("one step expected");
    };
    assert_eq!(step.range, edit.trim);
    assert!(matches!(
        step.kind,
        ExportKind::Encode(EncodeSettings {
            video: VideoRate::Quality { crf: EXACT_CUT_CRF },
            short_side: None,
            ..
        })
    ));
}

#[test]
fn an_exact_cut_already_on_a_keyframe_is_only_copied() {
    let edit = AttachmentEdit {
        cut: TrimCut::Exact,
        ..trim(4_128_178, 9_000_000)
    };
    let plan = plan(&phone(), &edit, both()).unwrap();
    assert_eq!(plan.steps[0].kind, ExportKind::Remux);
}

#[test]
fn an_exact_cut_without_an_encoder_is_refused() {
    let edit = AttachmentEdit {
        cut: TrimCut::Exact,
        ..trim(4_000_000, 9_000_000)
    };
    let remux_only = ExportCapabilities::new(true, false);
    assert_eq!(
        plan(&phone(), &edit, remux_only),
        Err(ExportRefusal::NoEncoder)
    );
    assert!(plan(&phone(), &trim(4_000_000, 9_000_000), remux_only).is_ok());
}

#[test]
fn nothing_runs_without_tools() {
    let none = ExportCapabilities::default();
    assert_eq!(
        plan(&phone(), &trim(0, 5_000_000), none),
        Err(ExportRefusal::NoTools)
    );
}

#[test]
fn fit_copies_first_when_the_kept_part_may_already_fit() {
    // 10 s of the 295 MiB replay is ~24.6 MiB in proportion: under 25 MiB.
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo {
            max_bytes: 25 * MIB,
        },
        ..trim(20_000_000, 30_000_000)
    };
    let plan = plan(&replay(), &edit, both()).unwrap();
    assert_eq!(plan.steps.len(), 2);
    assert_eq!(plan.steps[0].kind, ExportKind::Remux);
    assert!(matches!(plan.steps[1].kind, ExportKind::Encode(_)));
    assert!(!plan.expected.reencodes);
}

#[test]
fn fit_reencodes_at_a_bitrate_that_fills_no_more_than_the_ceiling() {
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo {
            max_bytes: 25 * MIB,
        },
        ..trim(4_000_000, 9_000_000)
    };
    let facts = phone();
    let plan = plan(&facts, &edit, both()).unwrap();
    // 5 s of the phone clip is ~6 MB: the copy is tried first.
    assert_eq!(plan.steps[0].kind, ExportKind::Remux);
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo { max_bytes: 4 * MIB },
        ..edit
    };
    let plan = super::plan(&facts, &edit, both()).unwrap();
    let [step] = plan.steps.as_slice() else {
        panic!("only the encode is planned: the copy cannot fit");
    };
    // Exact range: one re-encode trims and resizes.
    assert_eq!(step.range, edit.trim);
    let ExportKind::Encode(settings) = step.kind else {
        panic!("an encode");
    };
    let VideoRate::TwoPass { bps } = settings.video else {
        panic!("two passes");
    };
    let audio = u64::from(settings.audio_bps);
    assert!(budget::bytes_for(bps + audio, 5_000_000) <= 4 * MIB);
    assert!(plan.expected.bytes <= 4 * MIB && plan.expected.reencodes);
    assert_eq!(settings.short_side, None);
}

#[test]
fn fit_never_asks_more_than_the_source_bitrate() {
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo {
            max_bytes: 100 * MIB,
        },
        cut: TrimCut::Exact,
        ..trim(4_000_000, 9_000_000)
    };
    let plan = plan(&phone(), &edit, both()).unwrap();
    let ExportKind::Encode(EncodeSettings {
        video: VideoRate::TwoPass { bps },
        ..
    }) = plan.steps[plan.steps.len() - 1].kind
    else {
        panic!("an encode");
    };
    assert_eq!(bps, 9_710_386);
}

#[test]
fn fit_is_held_to_the_attachment_limit() {
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo {
            max_bytes: u64::MAX,
        },
        ..trim(0, 60_000_000)
    };
    assert_eq!(
        plan(&replay(), &edit, both()).unwrap().max_bytes,
        MAX_ATTACHMENT_BYTES
    );
}

#[test]
fn a_lower_resolution_waits_for_consent_and_then_is_used() {
    // 60 s of 1440p60 in 10 MiB: about 1.2 Mbit/s of video, a 480p rung at 60 fps.
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo {
            max_bytes: 10 * MIB,
        },
        ..trim(0, 60_000_000)
    };
    let Err(ExportRefusal::NeedsLowerResolution { short_side }) = plan(&replay(), &edit, both())
    else {
        panic!("consent is needed first");
    };
    assert!(short_side < 1440);
    let agreed = AttachmentEdit {
        allow_height: Some(short_side),
        ..edit
    };
    let plan = plan(&replay(), &agreed, both()).unwrap();
    assert_eq!(plan.expected.short_side, Some(short_side));
    // Consent to a higher side than now fits doesn't cover a lower one.
    let stale = AttachmentEdit {
        allow_height: Some(short_side + 1),
        ..edit
    };
    assert!(matches!(
        super::plan(&replay(), &stale, both()),
        Err(ExportRefusal::NeedsLowerResolution { .. })
    ));
}

#[test]
fn a_size_too_small_for_the_length_is_refused_not_mush() {
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo { max_bytes: MIB },
        ..trim(0, 110_000_000)
    };
    assert_eq!(plan(&replay(), &edit, both()), Err(ExportRefusal::TooSmall));
}

#[test]
fn a_reencode_refuses_ten_bits_odd_chroma_and_streams_it_would_drop() {
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo { max_bytes: MIB },
        ..trim(0, 5_000_000)
    };
    let mut ten_bit = phone();
    if let Some(video) = ten_bit.video.as_mut() {
        video.bit_depth = 10;
        video.hdr = true;
    }
    assert_eq!(
        plan(&ten_bit, &edit, both()),
        Err(ExportRefusal::HighBitDepth)
    );
    let mut chroma = phone();
    if let Some(video) = chroma.video.as_mut() {
        video.chroma = Chroma::Yuv422;
    }
    assert_eq!(plan(&chroma, &edit, both()), Err(ExportRefusal::Chroma));
    let mut subtitled = phone();
    subtitled.other_streams = 1;
    assert_eq!(
        plan(&subtitled, &edit, both()),
        Err(ExportRefusal::ExtraStreams)
    );
    let anonymized = AttachmentEdit {
        anonymize: Anonymize::Required,
        ..edit
    };
    // Anonymizing removes those streams anyway: the refusal is the size's, no longer theirs.
    assert!(!matches!(
        plan(&subtitled, &anonymized, both()),
        Err(ExportRefusal::ExtraStreams)
    ));
}

#[test]
fn eight_bit_hdr_is_reencoded_with_its_colour_kept() {
    // An iPhone's HLG H.264 is 8-bit: the exporter keeps its transfer and primaries.
    let mut hlg = phone();
    if let Some(video) = hlg.video.as_mut() {
        video.hdr = true;
    }
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo { max_bytes: MIB },
        ..trim(0, 3_000_000)
    };
    assert!(plan(&hlg, &edit, both()).is_ok());
}

#[test]
fn a_lossless_cut_of_a_container_that_cannot_be_copied_is_refused() {
    let mut avi = phone();
    avi.container = ProbedContainer::Other;
    assert_eq!(
        plan(&avi, &trim(1_000_000, 5_000_000), both()),
        Err(ExportRefusal::CannotCopy)
    );
}

#[test]
fn ranges_are_clamped_and_tiny_ones_refused() {
    assert_eq!(
        plan(&phone(), &trim(5_000_000, 5_050_000), both()),
        Err(ExportRefusal::RangeTooShort)
    );
    assert_eq!(
        plan(&phone(), &trim(9_000_000, 3_000_000), both()),
        Err(ExportRefusal::RangeTooShort)
    );
    let plan = plan(&phone(), &trim(16_500_000, u64::MAX), both()).unwrap();
    assert_eq!(
        plan.expected.range.map(|range| range.end_us),
        Some(17_188_856)
    );
}

#[test]
fn an_overshoot_is_corrected_once_from_the_plan() {
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo { max_bytes: 4 * MIB },
        ..trim(4_000_000, 9_000_000)
    };
    let facts = phone();
    let plan = plan(&facts, &edit, both()).unwrap();
    let step = plan.steps[0];
    let audio = audio_bytes(&facts, &step);
    let retry = correct(&step, plan.max_bytes, 5 * MIB, audio).unwrap();
    let (ExportKind::Encode(first), ExportKind::Encode(second)) = (step.kind, retry.kind) else {
        panic!("encodes");
    };
    let (VideoRate::TwoPass { bps: before }, VideoRate::TwoPass { bps: after }) =
        (first.video, second.video)
    else {
        panic!("two passes");
    };
    assert!(after < before);
    assert_eq!(retry.range, step.range);
    let copy = ExportStep {
        range: None,
        kind: ExportKind::Remux,
    };
    assert_eq!(correct(&copy, MIB, 2 * MIB, 0), None);
}

#[test]
fn a_low_bitrate_source_keeps_its_resolution_when_the_size_has_room() {
    // 720p30 at 1 Mbit/s, under the ladder's 1.2 Mbit/s floor for 720p: it already looks as it
    // does at that rate, so an exact cut in a roomy size neither asks nor downscales.
    let mut facts = phone();
    if let Some(video) = facts.video.as_mut() {
        *video = VideoFacts::new(VideoCoding::H264, 1280, 720);
        video.frame_rate = FrameRate::new(30, 1);
        video.bitrate_bps = Some(1_000_000);
    }
    let edit = AttachmentEdit {
        size: SizeChoice::FitTo {
            max_bytes: 50 * MIB,
        },
        cut: TrimCut::Exact,
        ..trim(4_000_000, 9_000_000)
    };
    let plan = plan(&facts, &edit, both()).unwrap();
    assert_eq!(plan.expected.short_side, None);
    let ExportKind::Encode(EncodeSettings {
        video: VideoRate::TwoPass { bps },
        ..
    }) = plan.steps[plan.steps.len() - 1].kind
    else {
        panic!("an encode");
    };
    assert_eq!(bps, 1_000_000);
}

#[test]
fn a_source_whose_shown_part_starts_past_its_first_keyframe_is_never_copied() {
    // An earlier lossless cut: its pre-roll hidden, its first shown keyframe a GOP in.
    let mut facts = replay();
    facts.keyframes_us = Arc::from([1_800_000, 3_800_000].as_slice());
    let mut edit = trim(500_000, 3_000_000);
    assert_eq!(plan(&facts, &edit, both()), Err(ExportRefusal::CannotCopy));
    edit.cut = TrimCut::Exact;
    let exact = plan(&facts, &edit, both()).map(|plan| plan.expected.reencodes);
    assert_eq!(exact, Ok(true), "an exact cut re-encodes it instead");
    let fit = AttachmentEdit {
        size: SizeChoice::FitTo {
            max_bytes: 90 * 1024 * 1024,
        },
        allow_height: Some(1080),
        ..AttachmentEdit::default()
    };
    let steps = plan(&facts, &fit, both()).map(|plan| plan.steps.len());
    assert_eq!(
        steps,
        Ok(1),
        "a size goes straight to its encode, no copy first"
    );
}
