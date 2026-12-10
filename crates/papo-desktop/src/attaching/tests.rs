//! The rules of §14.1 against the SDK's limits.

use super::*;

const MIB: u64 = 1024 * 1024;

fn file(name: &str, size_bytes: u64) -> Offered {
    Offered::File {
        name: name.to_owned(),
        size_bytes,
        editable_video: false,
    }
}

fn video(name: &str, size_bytes: u64) -> Offered {
    Offered::File {
        name: name.to_owned(),
        size_bytes,
        editable_video: true,
    }
}

#[test]
fn an_oversized_video_is_taken_to_be_trimmed_or_fitted_and_counts_once_prepared() {
    let plan = plan(
        &[
            video("trip.mov", 640 * MIB),
            file("a.jpg", 99 * MIB),
            file("big.pdf", MAX_ATTACHMENT_BYTES + 1),
        ],
        0,
        0,
    );
    // The video takes no room yet: the picture still fits beside it.
    assert_eq!(plan.taken, [0, 1]);
    assert_eq!(
        plan.refused,
        Some(Refused::TooLarge {
            name: "big.pdf".to_owned()
        })
    );
}

#[test]
fn a_video_over_the_editable_limit_is_refused_with_that_limit() {
    let plan = plan(&[video("day.mp4", MAX_EDITABLE_VIDEO_BYTES + 1)], 0, 0);
    assert_eq!(plan.taken, [0_usize; 0]);
    assert_eq!(
        plan.refused,
        Some(Refused::TooLargeToEdit {
            name: "day.mp4".to_owned()
        })
    );
}

#[test]
fn only_mp4_mov_and_matroska_videos_are_editable() {
    assert!(editable_video(b"\0\0\0\x20ftypisom", &TileKind::Video));
    assert!(editable_video(
        &[0x1A, 0x45, 0xDF, 0xA3, 0x01],
        &TileKind::Video
    ));
    assert!(!editable_video(b"RIFF\0\0\0\0AVI LIST", &TileKind::Video));
    assert!(!editable_video(b"\0\0\0\x20ftypM4A ", &TileKind::Audio));
}

#[test]
fn files_within_the_limits_are_all_taken() {
    let plan = plan(&[file("a.jpg", MIB), file("b.pdf", 2 * MIB)], 0, 0);
    assert_eq!(plan.taken, [0, 1]);
    assert_eq!(plan.refused, None);
}

#[test]
fn one_file_over_the_limit_is_named_and_the_others_still_go() {
    let plan = plan(
        &[
            file("big.mkv", MAX_ATTACHMENT_BYTES + 1),
            file("a.jpg", MIB),
        ],
        0,
        0,
    );
    assert_eq!(plan.taken, [1]);
    assert_eq!(
        plan.refused,
        Some(Refused::TooLarge {
            name: "big.mkv".to_owned()
        })
    );
}

#[test]
fn several_files_over_the_limit_are_counted() {
    let over = MAX_ATTACHMENT_BYTES + 1;
    let plan = plan(&[file("a", over), file("b", over)], 0, 0);
    assert_eq!(plan.taken, [0_usize; 0]);
    assert_eq!(plan.refused, Some(Refused::ManyTooLarge { count: 2 }));
}

#[test]
fn a_full_tray_takes_up_to_ten_and_says_so() {
    let offered: Vec<Offered> = (0..4).map(|n| file(&n.to_string(), 1)).collect();
    let plan = plan(&offered, MAX_ATTACHMENTS_PER_MESSAGE - 2, 0);
    assert_eq!(plan.taken, [0, 1]);
    assert_eq!(plan.refused, Some(Refused::TooMany));
}

#[test]
fn files_too_large_together_are_refused_once_the_total_would_pass() {
    let half = MAX_MESSAGE_ATTACHMENT_BYTES / 2;
    let plan = plan(&[file("a", half), file("b", half + 1)], 0, 0);
    assert_eq!(plan.taken, [0]);
    assert_eq!(plan.refused, Some(Refused::TooMuchTogether));
}

#[test]
fn folders_and_unreadable_files_are_refused_and_the_rest_taken() {
    let plan = plan(
        &[
            Offered::Folder,
            file("a.jpg", 1),
            Offered::Unreadable {
                name: "gone.txt".to_owned(),
            },
        ],
        0,
        0,
    );
    assert_eq!(plan.taken, [1]);
    assert_eq!(plan.refused, Some(Refused::Folder));
    let plan = super::plan(
        &[Offered::Unreadable {
            name: "gone.txt".to_owned(),
        }],
        0,
        0,
    );
    assert_eq!(
        plan.refused,
        Some(Refused::Unreadable {
            name: "gone.txt".to_owned()
        })
    );
}

#[test]
fn pasted_pictures_are_numbered_from_two() {
    let held = ["image.png".to_owned(), "image (2).png".to_owned()];
    let taken = |name: &str| held.iter().any(|held| held == name);
    assert_eq!(pasted_name("image.png", |_| false), "image.png");
    assert_eq!(pasted_name("image.png", taken), "image (3).png");
    assert_eq!(pasted_name("imagem.png", taken), "imagem.png");
}

#[test]
fn the_extension_block_shows_up_to_four_letters() {
    assert_eq!(extension_label("relatório.pdf"), "PDF");
    assert_eq!(extension_label("capture.webm.part"), "PART");
    assert_eq!(extension_label("notes.markdown"), "MARK");
    assert_eq!(extension_label("README"), "");
    assert_eq!(extension_label(".bashrc"), "");
}
