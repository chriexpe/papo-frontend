//! Call video subscription interest (`docs/design.md` §17.2, §17.5, §17.7): receive only video
//! that is actually seen, never resubscribing a tile that stays visible across viewer open/close
//! or layout switches, keeping at most the corner talker and one recent talker in Picture alone,
//! dropping everything when the window hides, and leaving share audio and your preview untouched.
//! No SDK runs: the tests post the SDK's call views with an injected clock and inspect the exact
//! commands emitted by `CallVideos::reconcile`.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use papo_sdk::{CallPhase, LocalAudio, SpeakingState, Uuid, VideoKind, VideoTarget};
use papo_sdk_ui::{ClientCall, RECENT_TALKER_WINDOW};
use rune::{Key, Runtime};
use tokio::sync::mpsc;

use super::call_camera::{post, with_camera};
use super::calls::{hangout, lumen, open_hangout, sent};
use super::composer::channel_id;
use super::navigation::click;
use super::{FRAME_S, Shell, press};
use crate::call::control::Command;
use crate::call::fixtures::active;
use crate::call_arrangement::CallLayout;
use crate::call_spotlight::TileKey;
use crate::call_videos::VideoCommand;
use crate::channel_pane::channel_key;

thread_local! {
    /// Per-test monotonic fake clock offset in milliseconds for deterministic `Talkers` recency.
    static CLOCK_MS: Cell<u64> = const { Cell::new(0) };
}

fn base_instant() -> Instant {
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

pub(super) fn fake_now() -> Instant {
    base_instant() + Duration::from_millis(CLOCK_MS.with(Cell::get))
}

pub(super) fn set_clock_ms(ms: u64) {
    CLOCK_MS.with(|clock| clock.set(ms));
}

pub(super) fn camera(n: u128) -> VideoTarget {
    VideoTarget {
        participant: Uuid::from_u128(n),
        kind: VideoKind::Camera,
    }
}

pub(super) fn screen(n: u128) -> VideoTarget {
    VideoTarget {
        participant: Uuid::from_u128(n),
        kind: VideoKind::Screen,
    }
}

fn tile_key(n: u128) -> String {
    format!("call-tile-{}", Uuid::from_u128(n))
}

fn pick_viewer_layout(rt: &mut Runtime<Shell>, name: &str) {
    click(rt, crate::call_viewer::VIEWER_LAYOUT_KEY);
    click(rt, &format!("call-layout-{name}"));
}

/// Active call with `others`, whose `cameras`, `screens`, `screen_audio`, and `talking` sets are
/// configured explicitly.
pub(super) fn call_view(
    attempt: u64,
    your_camera: bool,
    others: &[u128],
    cameras: &[u128],
    screens: &[u128],
    screen_audio: &[u128],
    talking: &[u128],
) -> ClientCall {
    let ClientCall::Active(mut view) = active(
        lumen(),
        attempt,
        hangout(),
        CallPhase::Connected,
        LocalAudio::Live,
        others,
        talking,
    ) else {
        unreachable!("an active call");
    };
    view.settings.camera_on = your_camera;
    for participant in &mut view.participants {
        let id = participant.user.as_u128();
        if let Some(device) = participant.device.as_mut() {
            device.camera_on = if participant.user == lumen().user() {
                your_camera
            } else {
                cameras.contains(&id)
            };
            device.screen_sharing = screens.contains(&id);
            device.screen_audio = screen_audio.contains(&id);
        }
        participant.speaking = if talking.contains(&id) {
            SpeakingState::Selected
        } else {
            SpeakingState::NotSelected
        };
    }
    ClientCall::Active(view)
}

/// Video commands emitted since the last drain.
pub(super) fn video_commands(inbox: &mut mpsc::UnboundedReceiver<Command>) -> Vec<VideoCommand> {
    sent(inbox)
        .into_iter()
        .filter_map(|command| match command {
            Command::Video { video, .. } => Some(video),
            _ => None,
        })
        .collect()
}

/// Share-sound control commands emitted since the last drain.
fn share_sound_commands(inbox: &mut mpsc::UnboundedReceiver<Command>) -> Vec<Vec<Uuid>> {
    sent(inbox)
        .into_iter()
        .filter_map(|command| match command {
            Command::Control {
                control: crate::call::Control::ShareSound(publishers),
                ..
            } => Some(publishers),
            _ => None,
        })
        .collect()
}

/// Asserts that `commands` contains no Bind/Unbind and at most one Interest update matching
/// `expected` (as a set), and returns that Interest target list.
pub(super) fn expect_interest(commands: &[VideoCommand], expected: &[VideoTarget]) {
    let mut interests = Vec::new();
    for command in commands {
        match command {
            VideoCommand::Interest(targets) => interests.push(targets.clone()),
            VideoCommand::Bind { .. } | VideoCommand::Unbind { .. } => {
                panic!("unexpected bind/unbind: {commands:?}");
            }
            VideoCommand::Preview(_) => {}
        }
    }
    assert_eq!(
        interests.len(),
        1,
        "expected one interest update, got {commands:?}"
    );
    let actual_set: BTreeSet<_> = interests[0].iter().copied().collect();
    let expected_set: BTreeSet<_> = expected.iter().copied().collect();
    assert_eq!(actual_set, expected_set, "interest mismatch: {interests:?}");
}

#[test]
fn viewer_open_covers_stage_without_resubscribing_visible_tiles() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    // People 2, 3, 4 with cameras on; 3 also shares a screen with audio.
    post(
        &mut rt,
        call_view(7, true, &[2, 3, 4], &[2, 3, 4], &[3], &[3], &[]),
    );
    let initial = sent(&mut inbox);
    let initial_interest: Vec<_> = initial
        .iter()
        .filter_map(|command| match command {
            Command::Video {
                video: VideoCommand::Interest(targets),
                ..
            } => Some(targets.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(initial_interest.len(), 1);
    assert_eq!(
        initial_interest[0].iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([camera(2), camera(3), camera(4), screen(3)]),
        "stage alone wants every video on stage"
    );

    // Spotlight person 2 on stage: every tile still shows (2 spotlit + column), zero commands.
    click(&mut rt, &tile_key(2));
    assert!(
        video_commands(&mut inbox).is_empty(),
        "spotlight on stage keeps the same visible set"
    );

    // Open viewer on person 2 (default Automatic shows everyone): zero commands.
    click(&mut rt, &format!("{}-full-screen", tile_key(2)));
    assert!(
        video_commands(&mut inbox).is_empty(),
        "opening viewer in Automatic shows the same set as the stage"
    );

    // Switch viewer to Grid: still everyone, zero commands.
    pick_viewer_layout(&mut rt, "grid");
    assert!(
        video_commands(&mut inbox).is_empty(),
        "viewer Grid keeps the same set"
    );

    // Switch viewer to Picture alone on person 2: stage is covered, so only 2's camera stays
    // subscribed, your preview unbinds (covered), and share audio is never touched.
    rt.update(|shell, tx| {
        shell.call_full_screen_pressed(TileKey::camera(Uuid::from_u128(2)), tile_key(2), tx);
    });
    rt.frame(FRAME_S);
    assert!(video_commands(&mut inbox).is_empty());
    pick_viewer_layout(&mut rt, "alone");
    let cmds = sent(&mut inbox);
    assert!(
        cmds.iter().all(|command| !matches!(
            command,
            Command::Control {
                control: crate::call::Control::ShareSound(_),
                ..
            }
        )),
        "share audio never follows video"
    );
    let videos: Vec<_> = cmds
        .into_iter()
        .filter_map(|command| match command {
            Command::Video { video, .. } => Some(video),
            _ => None,
        })
        .collect();
    expect_interest(&videos, &[camera(2)]);
    assert!(
        videos
            .iter()
            .any(|command| matches!(command, VideoCommand::Preview(None))),
        "your tile is covered in someone else's Picture alone"
    );

    // Close viewer back to stage: restores everyone and your preview without unbinding 2.
    press(&mut rt, Key::Escape);
    let videos = video_commands(&mut inbox);
    expect_interest(&videos, &[camera(2), camera(3), camera(4), screen(3)]);
    assert!(
        videos
            .iter()
            .any(|command| matches!(command, VideoCommand::Preview(Some(_)))),
        "your preview returns with the stage"
    );
}

#[test]
fn viewer_open_over_floating_video_excludes_covered_floating_picture() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(
        &mut rt,
        call_view(7, true, &[2, 3, 4], &[2, 3, 4], &[3], &[3], &[]),
    );
    // Spotlight person 2 and remember Picture alone on the viewer.
    click(&mut rt, &tile_key(2));
    click(&mut rt, &format!("{}-full-screen", tile_key(2)));
    pick_viewer_layout(&mut rt, "alone");
    press(&mut rt, Key::Escape);
    sent(&mut inbox);

    // Leave to another channel: floating video takes the spotlit picture (camera 2).
    click(&mut rt, &channel_key(&channel_id(1)));
    rt.frame(FRAME_S);
    let videos = video_commands(&mut inbox);
    expect_interest(&videos, &[camera(2)]);
    assert!(
        videos
            .iter()
            .any(|command| matches!(command, VideoCommand::Preview(None))),
        "floating video doesn't show your camera"
    );

    // Open viewer from floating video (remembered Picture alone on camera 2): exact same target,
    // zero commands.
    click(&mut rt, "call-floating-video-full-screen");
    assert_eq!(
        rt.state
            .calls
            .presentation
            .viewer()
            .map(|viewer| viewer.layout),
        Some(CallLayout::Alone)
    );
    assert!(
        video_commands(&mut inbox).is_empty(),
        "floating camera 2 -> viewer Picture alone on camera 2 emits no commands"
    );

    // Switch viewer to Grid -> shows everyone; then view person 4 in Picture alone: floating
    // camera 2 is covered by the viewer and must NOT stay in interest.
    pick_viewer_layout(&mut rt, "grid");
    let videos = video_commands(&mut inbox);
    expect_interest(&videos, &[camera(2), camera(3), camera(4), screen(3)]);
    rt.update(|shell, tx| {
        shell.call_full_screen_pressed(TileKey::camera(Uuid::from_u128(4)), tile_key(4), tx);
    });
    rt.frame(FRAME_S);
    assert!(video_commands(&mut inbox).is_empty());
    pick_viewer_layout(&mut rt, "alone");
    let videos = video_commands(&mut inbox);
    expect_interest(&videos, &[camera(4)]);

    // Close viewer back to floating video (camera 2): drops 4, restores 2.
    press(&mut rt, Key::Escape);
    let videos = video_commands(&mut inbox);
    expect_interest(&videos, &[camera(2)]);
}

#[test]
fn picture_alone_talker_transitions_keep_current_and_one_recent_without_churn() {
    set_clock_ms(10_000);
    let (mut rt, mut inbox) = with_camera(true);
    rt.state.instants = fake_now;
    open_hangout(&mut rt);

    // Featured F=2, talkers A=3, B=4, C=5; all have cameras on, 2 also shares screen with audio.
    post(
        &mut rt,
        call_view(7, false, &[2, 3, 4, 5], &[2, 3, 4, 5], &[2], &[2], &[]),
    );
    sent(&mut inbox);

    // Open viewer on F=2's camera, placed once its room is laid out, then in Picture alone.
    click(&mut rt, &format!("{}-full-screen", tile_key(2)));
    rt.frame(FRAME_S);
    rt.frame(FRAME_S);
    sent(&mut inbox);
    pick_viewer_layout(&mut rt, "alone");
    let videos = video_commands(&mut inbox);
    expect_interest(&videos, &[camera(2)]);

    // Featured person F=2 talks: no corner subscription.
    set_clock_ms(11_000);
    post(
        &mut rt,
        call_view(7, false, &[2, 3, 4, 5], &[2, 3, 4, 5], &[2], &[2], &[2]),
    );
    assert!(
        video_commands(&mut inbox).is_empty(),
        "featured camera talking adds no corner subscription"
    );

    // A=3 starts talking: A is subscribed.
    set_clock_ms(12_000);
    post(
        &mut rt,
        call_view(7, false, &[2, 3, 4, 5], &[2, 3, 4, 5], &[2], &[2], &[3]),
    );
    expect_interest(&video_commands(&mut inbox), &[camera(2), camera(3)]);

    // B=4 takes over: B is added and A is kept as the recent talker.
    set_clock_ms(13_000);
    post(
        &mut rt,
        call_view(7, false, &[2, 3, 4, 5], &[2, 3, 4, 5], &[2], &[2], &[4]),
    );
    expect_interest(
        &video_commands(&mut inbox),
        &[camera(2), camera(3), camera(4)],
    );

    // Past A's 300 ms ring hold (still within 8 s recency): same set, no commands.
    set_clock_ms(13_500);
    rt.update(|shell, tx| {
        let wake = shell.calls.wake_s.expect("ring-hold wake scheduled");
        shell.poll_call(wake, tx);
    });
    assert!(
        video_commands(&mut inbox).is_empty(),
        "A stays subscribed as recent talker after its ring hold ends"
    );

    // A=3 talks again: no new commands!
    set_clock_ms(14_000);
    post(
        &mut rt,
        call_view(7, false, &[2, 3, 4, 5], &[2, 3, 4, 5], &[2], &[2], &[3]),
    );
    assert!(
        video_commands(&mut inbox).is_empty(),
        "back-and-forth A -> B -> A emits no commands"
    );

    // C=5 takes over: oldest of A/B (B=4) is dropped, C=5 is added, A=3 is kept.
    set_clock_ms(15_000);
    post(
        &mut rt,
        call_view(7, false, &[2, 3, 4, 5], &[2, 3, 4, 5], &[2], &[2], &[5]),
    );
    expect_interest(
        &video_commands(&mut inbox),
        &[camera(2), camera(3), camera(5)],
    );

    // Everyone stops talking: past ring hold, C=5 stays as the 1 recent talker (A=3 dropped).
    set_clock_ms(16_000);
    post(
        &mut rt,
        call_view(7, false, &[2, 3, 4, 5], &[2, 3, 4, 5], &[2], &[2], &[]),
    );
    // At 16_000, C's ring holds for 300 ms (A's expired at 15_300), so C is corner + A recent.
    assert!(video_commands(&mut inbox).is_empty());
    set_clock_ms(16_400);
    rt.update(|shell, tx| {
        let wake = shell.calls.wake_s.expect("ring-hold wake scheduled");
        shell.poll_call(wake, tx);
    });
    // Now nobody is ringed; only the 1 most recent talker (C=5) stays.
    expect_interest(&video_commands(&mut inbox), &[camera(2), camera(5)]);

    // After RECENT_TALKER_WINDOW (8 s from 16_000), C=5 expires and is dropped on the scheduled wake.
    let expiry_ms = 16_000 + u64::try_from(RECENT_TALKER_WINDOW.as_millis()).unwrap();
    set_clock_ms(expiry_ms);
    rt.update(|shell, tx| {
        let wake = shell.calls.wake_s.expect("recency expiry wake scheduled");
        shell.poll_call(wake, tx);
    });
    expect_interest(&video_commands(&mut inbox), &[camera(2)]);

    // Share audio was never changed through any of those transitions.
    assert_eq!(share_sound_commands(&mut inbox), Vec::<Vec<Uuid>>::new());
}

#[test]
fn hidden_window_asks_for_no_video_and_restores_the_same_set_when_shown_again() {
    set_clock_ms(30_000);
    let (mut rt, mut inbox) = with_camera(true);
    rt.state.instants = fake_now;
    open_hangout(&mut rt);
    post(
        &mut rt,
        call_view(7, true, &[2, 3], &[2, 3], &[2], &[2], &[3]),
    );
    sent(&mut inbox);

    // Viewer open in Picture alone on 2's screen while 3 talks -> [screen(2), camera(3)].
    rt.update(|shell, tx| {
        shell.call_full_screen_pressed(TileKey::screen(Uuid::from_u128(2)), tile_key(2), tx);
    });
    rt.frame(FRAME_S);
    pick_viewer_layout(&mut rt, "alone");
    expect_interest(&video_commands(&mut inbox), &[screen(2), camera(3)]);

    // Hide window: asks for no video, unbinds preview if any, share audio untouched.
    rt.update(|shell, tx| shell.window_visibility(false, tx));
    let cmds = sent(&mut inbox);
    assert!(
        cmds.iter().all(|command| !matches!(
            command,
            Command::Control {
                control: crate::call::Control::ShareSound(_),
                ..
            }
        )),
        "hiding the window never touches share audio"
    );
    let videos: Vec<_> = cmds
        .into_iter()
        .filter_map(|command| match command {
            Command::Video { video, .. } => Some(video),
            _ => None,
        })
        .collect();
    expect_interest(&videos, &[]);

    // Show window again: restores the exact same set [screen(2), camera(3)].
    rt.update(|shell, tx| shell.window_visibility(true, tx));
    expect_interest(&video_commands(&mut inbox), &[screen(2), camera(3)]);

    // Viewing your own camera in Picture alone binds your preview and asks for no remote cameras
    // once nobody talked recently.
    set_clock_ms(40_000);
    post(
        &mut rt,
        call_view(7, true, &[2, 3], &[2, 3], &[2], &[2], &[]),
    );
    set_clock_ms(49_000);
    rt.update(|shell, tx| {
        let wake = shell.calls.wake_s.expect("recency wake scheduled");
        shell.poll_call(wake, tx);
    });
    expect_interest(&video_commands(&mut inbox), &[screen(2)]);

    // Featured screen share: its sharer talking still gets their camera in the corner.
    set_clock_ms(50_000);
    post(
        &mut rt,
        call_view(7, true, &[2, 3], &[2, 3], &[2], &[2], &[2]),
    );
    expect_interest(&video_commands(&mut inbox), &[screen(2), camera(2)]);

    set_clock_ms(51_000);
    post(
        &mut rt,
        call_view(7, true, &[2, 3], &[2, 3], &[2], &[2], &[]),
    );
    set_clock_ms(60_000);
    rt.update(|shell, tx| {
        let wake = shell.calls.wake_s.expect("recency wake scheduled");
        shell.poll_call(wake, tx);
    });
    expect_interest(&video_commands(&mut inbox), &[screen(2)]);

    rt.update(|shell, tx| {
        shell.call_full_screen_pressed(TileKey::camera(lumen().user()), tile_key(1), tx);
    });
    rt.frame(FRAME_S);
    let videos = video_commands(&mut inbox);
    expect_interest(&videos, &[]);
    assert!(
        videos
            .iter()
            .any(|command| matches!(command, VideoCommand::Preview(Some(_)))),
        "your preview stays bound when viewing your own camera alone"
    );
}

#[test]
fn returning_from_tray_after_recency_expiry_never_subscribes_to_expired_talker() {
    set_clock_ms(70_000);
    let (mut rt, mut inbox) = with_camera(true);
    rt.state.instants = fake_now;
    open_hangout(&mut rt);
    post(
        &mut rt,
        call_view(7, false, &[2, 3], &[2, 3], &[2], &[2], &[3]),
    );
    rt.update(|shell, tx| {
        shell.call_full_screen_pressed(TileKey::screen(Uuid::from_u128(2)), tile_key(2), tx);
    });
    rt.frame(FRAME_S);
    pick_viewer_layout(&mut rt, "alone");
    sent(&mut inbox);

    // Person 3 stops talking, then the window closes to the tray.
    set_clock_ms(71_000);
    post(
        &mut rt,
        call_view(7, false, &[2, 3], &[2, 3], &[2], &[2], &[]),
    );
    sent(&mut inbox);
    rt.update(|shell, _| shell.window_left());
    expect_interest(&video_commands(&mut inbox), &[]);

    // Return from tray after RECENT_TALKER_WINDOW has elapsed: a single Interest command asks
    // only for screen(2), never briefly subscribing to expired recent talker 3.
    let after_expiry_ms = 71_000 + u64::try_from(RECENT_TALKER_WINDOW.as_millis()).unwrap() + 100;
    set_clock_ms(after_expiry_ms);
    rt.update(|shell, tx| shell.window_visibility(true, tx));
    expect_interest(&video_commands(&mut inbox), &[screen(2)]);
}

#[test]
fn cameras_waiting_in_the_avatar_row_are_excluded_from_video_interest() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    let others: Vec<u128> = (2..=16).collect();
    post(
        &mut rt,
        call_view(7, false, &others, &others, &[2], &[], &[]),
    );
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    // More cameras than fit (or are received): the rest wait in the avatar row (§17.12).
    assert!(rt.find("call-row").is_some(), "expected the avatar row");

    let rendered_targets = rendered(&rt);
    assert!(
        rendered_targets.contains(&screen(2)),
        "spotlit screen must be rendered"
    );
    assert!(
        rendered_targets.len() < others.len() + 1,
        "overflow must hide some remote cameras: rendered {}",
        rendered_targets.len()
    );

    // Latest VideoCommand::Interest must match the exact set of rendered remote tiles.
    let latest_interest: BTreeSet<VideoTarget> = video_commands(&mut inbox)
        .into_iter()
        .rev()
        .find_map(|cmd| match cmd {
            VideoCommand::Interest(targets) => Some(targets.into_iter().collect()),
            _ => None,
        })
        .expect("expected VideoCommand::Interest");
    assert_eq!(
        latest_interest, rendered_targets,
        "video interest must match rendered tiles and exclude the avatar row's"
    );

    // The Grid: as many videos as the call receives (§17.12), the interest still the tiles drawn.
    click(&mut rt, crate::call_stage::LAYOUT_KEY);
    click(&mut rt, "call-layout-grid");
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    let rendered_targets = rendered(&rt);
    assert!(rendered_targets.len() <= crate::call_engine::received_videos());
    expect_interest(
        &video_commands(&mut inbox),
        &rendered_targets.into_iter().collect::<Vec<_>>(),
    );
}

/// The remote videos drawn as tiles now.
fn rendered(rt: &Runtime<Shell>) -> BTreeSet<VideoTarget> {
    let mut rendered_targets: BTreeSet<VideoTarget> = BTreeSet::new();
    for el in rt.elements() {
        let Some(key) = el.key.as_deref() else {
            continue;
        };
        if let Some(id) = key.strip_prefix("call-screen-")
            && let Ok(user) = Uuid::parse_str(id)
        {
            rendered_targets.insert(VideoTarget {
                participant: user,
                kind: VideoKind::Screen,
            });
        } else if let Some(id) = key.strip_prefix("call-tile-")
            && let Ok(user) = Uuid::parse_str(id)
            && user != lumen().user()
        {
            rendered_targets.insert(VideoTarget {
                participant: user,
                kind: VideoKind::Camera,
            });
        }
    }
    rendered_targets
}
