//! The call's presenters against the client's call as the SDK posts it: who is bound and when,
//! what is received, your preview, and a new call starting over.

use papo_sdk::{CallPhase, LocalAudio};
use papo_sdk_ui::ClientCall;

use super::*;
use crate::call::fixtures::{active, channel, me, user};

/// The client's call `attempt`, you and people `others`; `cameras` among them have theirs on.
fn call(attempt: u64, others: &[u128], cameras: &[u128]) -> ActiveCallView {
    let ClientCall::Active(mut view) = active(
        me(),
        attempt,
        channel(1),
        CallPhase::Connected,
        LocalAudio::Live,
        others,
        &[],
    ) else {
        unreachable!("an active call");
    };
    for participant in &mut view.participants {
        if let Some(device) = participant.device.as_mut() {
            device.camera_on = cameras.iter().any(|&n| user(n) == participant.user);
        }
    }
    view
}

fn camera(n: u128) -> VideoTarget {
    VideoTarget {
        participant: user(n),
        kind: VideoKind::Camera,
    }
}

/// The commands, without their fence, named for what they do.
fn said(commands: &[FencedVideoCommand]) -> Vec<String> {
    commands
        .iter()
        .map(|(_, _, command)| match command {
            VideoCommand::Bind {
                participant, kind, ..
            } => format!("bind {} {kind:?}", participant.as_u128()),
            VideoCommand::Unbind { participant, kind } => {
                format!("unbind {} {kind:?}", participant.as_u128())
            }
            VideoCommand::Interest(targets) => format!(
                "interest {:?}",
                targets
                    .iter()
                    .map(|target| target.participant.as_u128())
                    .collect::<Vec<_>>()
            ),
            VideoCommand::Preview(Some(_)) => "preview".to_owned(),
            VideoCommand::Preview(None) => "no preview".to_owned(),
        })
        .collect()
}

fn showing(targets: &[VideoTarget]) -> Wanted {
    Wanted {
        interest: targets.to_vec(),
        ..Wanted::default()
    }
}

#[test]
fn a_person_s_video_is_bound_once_and_received_only_while_shown() {
    let mut videos = CallVideos::default();
    let first = videos.reconcile(Some(&call(1, &[2, 3], &[2])), &Wanted::default());
    assert_eq!(
        said(&first),
        ["bind 2 Camera"],
        "a call starts wanting no video"
    );
    assert!(first.iter().all(|(account, attempt, _)| *account == me()
        && *attempt == CallAttemptId::from_raw(1)));

    let shown = videos.reconcile(Some(&call(1, &[2, 3], &[2])), &showing(&[camera(2)]));
    assert_eq!(said(&shown), ["interest [2]"]);
    // The same again asks nothing.
    assert!(
        videos
            .reconcile(Some(&call(1, &[2, 3], &[2])), &showing(&[camera(2)]))
            .is_empty()
    );
    // Hidden: no longer received, still bound.
    let hidden = videos.reconcile(Some(&call(1, &[2, 3], &[2])), &Wanted::default());
    assert_eq!(said(&hidden), ["interest []"]);
    assert!(
        videos
            .video(VideoKey::Person(user(2), VideoKind::Camera))
            .is_some()
    );
}

#[test]
fn a_camera_turned_off_and_on_keeps_its_binding_until_its_person_leaves() {
    let mut videos = CallVideos::default();
    videos.reconcile(Some(&call(1, &[2], &[2])), &Wanted::default());
    assert!(
        said(&videos.reconcile(Some(&call(1, &[2], &[])), &Wanted::default())).is_empty(),
        "off: nothing to unbind"
    );
    assert!(
        said(&videos.reconcile(Some(&call(1, &[2], &[2])), &Wanted::default())).is_empty(),
        "on again: the same presenter"
    );
    let left = videos.reconcile(Some(&call(1, &[], &[])), &Wanted::default());
    assert_eq!(said(&left), ["unbind 2 Camera"]);
}

#[test]
fn reordering_the_same_interest_set_sends_no_new_command() {
    let mut videos = CallVideos::default();
    let first = videos.reconcile(
        Some(&call(1, &[2, 3], &[2, 3])),
        &showing(&[camera(2), camera(3)]),
    );
    assert_eq!(
        said(&first),
        ["bind 2 Camera", "bind 3 Camera", "interest [2, 3]"]
    );
    assert!(
        videos
            .reconcile(
                Some(&call(1, &[2, 3], &[2, 3])),
                &showing(&[camera(3), camera(2), camera(3)]),
            )
            .is_empty(),
        "same set in a different order emits no command"
    );
}

#[test]
fn interest_names_only_bound_videos() {
    let mut videos = CallVideos::default();
    let commands = videos.reconcile(
        Some(&call(1, &[2, 3], &[2])),
        &showing(&[camera(3), camera(2)]),
    );
    assert_eq!(said(&commands), ["bind 2 Camera", "interest [2]"]);
}

#[test]
fn your_preview_is_bound_while_shown_and_a_new_one_each_time() {
    let mut videos = CallVideos::default();
    let wanted = Wanted {
        preview: true,
        mirrored: true,
        ..Wanted::default()
    };
    let on = videos.reconcile(Some(&call(1, &[], &[])), &wanted);
    assert_eq!(said(&on), ["preview"]);
    let first = match &on[0].2 {
        VideoCommand::Preview(Some(destination)) => destination.id(),
        _ => unreachable!(),
    };
    let off = videos.reconcile(Some(&call(1, &[], &[])), &Wanted::default());
    assert_eq!(said(&off), ["no preview"]);
    let again = videos.reconcile(Some(&call(1, &[], &[])), &wanted);
    match &again[0].2 {
        VideoCommand::Preview(Some(destination)) => assert_ne!(destination.id(), first),
        _ => panic!("a preview"),
    }
}

#[test]
fn a_new_call_starts_with_new_presenters_and_no_call_has_none() {
    let mut videos = CallVideos::default();
    videos.reconcile(Some(&call(1, &[2], &[2])), &showing(&[camera(2)]));
    let next = videos.reconcile(Some(&call(2, &[2], &[2])), &showing(&[camera(2)]));
    assert_eq!(said(&next), ["bind 2 Camera", "interest [2]"]);
    assert!(
        next.iter()
            .all(|(_, attempt, _)| *attempt == CallAttemptId::from_raw(2))
    );
    assert!(videos.reconcile(None, &Wanted::default()).is_empty());
    assert!(
        videos
            .video(VideoKey::Person(user(2), VideoKind::Camera))
            .is_none()
    );
}

/// Person `n` with their camera on or off, as a tile names them.
fn person(n: u128, camera: bool) -> Person {
    Person {
        user: user(n),
        name: None,
        you: false,
        talking: false,
        audio: crate::call::shown::PersonAudio::Heard,
        camera,
        sharing: false,
    }
}

#[test]
fn a_tile_keeps_its_picture_s_shape_while_its_camera_stays_on_in_the_call() {
    let tile = crate::call_spotlight::TileKey::camera(user(2));
    let wide = tile_aspect(Some(21.0 / 9.0));
    let square = NO_PICTURE_ASPECT;
    let mut videos = CallVideos::default();
    videos.reconcile(Some(&call(7, &[2, 3], &[2])), &showing(&[camera(2)]));
    assert_eq!(
        videos.tile_shape(tile, &person(2, true)),
        square,
        "no frame yet"
    );
    let video = videos
        .video(VideoKey::Person(user(2), VideoKind::Camera))
        .unwrap();
    video.show_test_frame(840, 360);
    videos.refresh(Instant::now());
    assert_eq!(videos.tile_shape(tile, &person(2, true)), wide);
    // Not received any more: the picture goes, its shape stays (no frame is kept).
    videos.reconcile(Some(&call(7, &[2, 3], &[2])), &showing(&[]));
    let video = videos
        .video(VideoKey::Person(user(2), VideoKind::Camera))
        .unwrap();
    video.drop_test_picture();
    assert!(!video.has_picture());
    assert!(videos.refresh(Instant::now()).changed);
    assert_eq!(videos.tile_shape(tile, &person(2, true)), wide);
    // Their camera turned off: the next one may be another shape.
    videos.reconcile(Some(&call(7, &[2, 3], &[])), &showing(&[]));
    assert_eq!(videos.tile_shape(tile, &person(2, true)), square);
    // Back on, shown, and then they leave: nothing of it stays.
    videos.reconcile(Some(&call(7, &[2, 3], &[2])), &showing(&[camera(2)]));
    let video = videos
        .video(VideoKey::Person(user(2), VideoKind::Camera))
        .unwrap();
    video.show_test_frame(840, 360);
    videos.refresh(Instant::now());
    videos.reconcile(Some(&call(7, &[3], &[])), &showing(&[]));
    assert_eq!(videos.tile_shape(tile, &person(2, true)), square);
    // And a new call starts with no shapes at all.
    videos.reconcile(Some(&call(7, &[2, 3], &[2])), &showing(&[camera(2)]));
    let video = videos
        .video(VideoKey::Person(user(2), VideoKind::Camera))
        .unwrap();
    video.show_test_frame(840, 360);
    videos.refresh(Instant::now());
    videos.reconcile(Some(&call(8, &[2, 3], &[2])), &showing(&[]));
    assert_eq!(videos.tile_shape(tile, &person(2, true)), square);
}
