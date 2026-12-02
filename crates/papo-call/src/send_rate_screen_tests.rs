//! The send-rate owner with a shared screen, on explicit times (`send_rate.rs`): the screen goes
//! first and keeps its size, stepping its frame rate; the camera fits into what it leaves and is
//! suspended before the screen gives up a step for it; neither starts a contest with the other.

use super::*;
use std::time::Duration;

const HD: Size = Size {
    width_px: 1280,
    height_px: 720,
};

/// The estimate that leaves `video_bps` for video, after voice and video's headers.
fn estimate_for(video_bps: u32) -> u32 {
    bps(f64::from(video_bps) / VIDEO_PAYLOAD_SHARE) + VOICE_RESERVE_BPS + 1
}

/// An owner with an estimator at `estimate_bps`, sending a screen and, when `camera`, an HD
/// camera.
fn owner(estimate_bps: u32, camera: bool) -> SendRate {
    let mut owner = SendRate::new(true);
    owner.estimate(estimate_bps);
    owner.screen(true);
    if camera {
        owner.camera(Some(HD));
    }
    owner
}

fn frames(target: Option<VideoTarget>) -> Option<u32> {
    match target? {
        VideoTarget::Send {
            frames_per_second, ..
        } => frames_per_second,
        VideoTarget::Suspended => None,
    }
}

fn height(target: Option<VideoTarget>) -> Option<u32> {
    match target? {
        VideoTarget::Send { size, .. } => size.map(|size| size.height_px),
        VideoTarget::Suspended => None,
    }
}

fn bitrate(target: Option<VideoTarget>) -> Option<u32> {
    match target? {
        VideoTarget::Send { bitrate_bps, .. } => Some(bitrate_bps),
        VideoTarget::Suspended => None,
    }
}

/// Decides every 500 ms for `span` with `measured`, returning the last decision.
fn hold(owner: &mut SendRate, now: &mut Instant, span: Duration, measured: Measured) -> Targets {
    let until = *now + span;
    let mut targets = owner.decide(*now, measured);
    while *now < until {
        *now += Duration::from_millis(500);
        targets = owner.decide(*now, measured);
    }
    targets
}

#[test]
fn the_screen_goes_first_and_the_camera_fits_into_the_rest() {
    let start = Instant::now();
    let video = 1_800_000;
    let mut owner = owner(estimate_for(video), true);
    let targets = owner.decide(start, Measured::default());
    // 30 frames a second at its own size, with all but the camera's lowest step.
    assert_eq!(
        targets.screen,
        Some(VideoTarget::Send {
            size: None,
            frames_per_second: Some(30),
            bitrate_bps: video - 120_000,
        })
    );
    assert_eq!(height(targets.camera), Some(180));
    assert_eq!(bitrate(targets.camera), Some(120_000));
}

#[test]
fn a_falling_budget_takes_the_screens_frames_never_its_size_then_suspends_it() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(estimate_for(1_500_000), false);
    let mut steps = Vec::new();
    for video in [1_500_000, 900_000, 400_000, 200_000] {
        owner.estimate(estimate_for(video));
        now += Duration::from_millis(500);
        let screen = owner.decide(now, Measured::default()).screen;
        if let Some(VideoTarget::Send { size, .. }) = screen {
            assert_eq!(size, None, "a screen keeps its size");
        }
        steps.push(frames(screen));
    }
    assert_eq!(steps, [Some(30), Some(15), Some(5), None]);
    assert_eq!(
        owner.decide(now, Measured::default()).screen,
        Some(VideoTarget::Suspended)
    );
}

#[test]
fn the_camera_is_suspended_before_the_screen_gives_up_a_step_for_it() {
    let start = Instant::now();
    // 700 kb/s: the screen's 15 frames a second need 600, the camera's lowest step 120.
    let mut owner = owner(estimate_for(700_000), true);
    let targets = owner.decide(start, Measured::default());
    assert_eq!(frames(targets.screen), Some(15));
    assert_eq!(bitrate(targets.screen), Some(600_000));
    assert_eq!(targets.camera, Some(VideoTarget::Suspended));
}

#[test]
fn the_screen_steps_up_only_when_it_leaves_the_cameras_floor() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(estimate_for(900_000), true);
    assert_eq!(
        frames(owner.decide(now, Measured::default()).screen),
        Some(15)
    );
    // 1.5 Mb/s covers 30 frames a second with its margin (1.44), but not with the camera's floor
    // beside it: the screen stays, the camera keeps sending.
    owner.estimate(estimate_for(1_500_000));
    let held = hold(
        &mut owner,
        &mut now,
        Duration::from_secs(20),
        Measured::default(),
    );
    assert_eq!(frames(held.screen), Some(15));
    assert_ne!(held.camera, Some(VideoTarget::Suspended));
    // 1.6 Mb/s covers both: up after the usual hold.
    owner.estimate(estimate_for(1_600_000));
    let stepped = hold(
        &mut owner,
        &mut now,
        Duration::from_secs(5),
        Measured::default(),
    );
    assert_eq!(frames(stepped.screen), Some(30));
    assert_ne!(stepped.camera, Some(VideoTarget::Suspended));
}

#[test]
fn a_suspended_camera_tries_again_without_the_estimate_only_beside_a_screen_at_its_top() {
    let start = Instant::now();
    // The screen at 15 frames a second, the camera suspended: a minute passes without a try.
    let mut now = start;
    let mut beside_15 = owner(estimate_for(700_000), true);
    for _ in 0..120 {
        let targets = beside_15.decide(now, Measured::default());
        assert_eq!(frames(targets.screen), Some(15));
        assert_eq!(targets.camera, Some(VideoTarget::Suspended), "no try");
        now += Duration::from_millis(500);
    }

    // The screen at 30 frames a second with nothing to spare: the camera tries its lowest step
    // after two resume holds (6 s), as it would alone.
    let mut now = start;
    let mut beside_30 = owner(estimate_for(1_250_000), true);
    let first = beside_30.decide(now, Measured::default());
    assert_eq!(frames(first.screen), Some(30));
    assert_eq!(first.camera, Some(VideoTarget::Suspended));
    let tried = hold(
        &mut beside_30,
        &mut now,
        Duration::from_secs(6),
        Measured::default(),
    );
    assert_eq!(height(tried.camera), Some(180));
}

#[test]
fn what_the_screens_encoder_puts_out_past_its_target_comes_out_of_the_cameras_share() {
    let start = Instant::now();
    let mut owner = owner(estimate_for(1_800_000), true);
    let measured = Measured {
        camera_bps: None,
        screen_bps: Some(1_750_000),
    };
    assert_eq!(
        owner.decide(start, measured).camera,
        Some(VideoTarget::Suspended)
    );
}

#[test]
fn a_screen_whose_encoder_keeps_overshooting_gives_up_frames() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(estimate_for(1_500_000), false);
    assert_eq!(
        frames(owner.decide(now, Measured::default()).screen),
        Some(30)
    );
    let over = Measured {
        camera_bps: None,
        screen_bps: Some(2_500_000),
    };
    let stepped = hold(&mut owner, &mut now, Duration::from_secs(5), over);
    assert_eq!(frames(stepped.screen), Some(15));
}

#[test]
fn without_an_estimator_all_video_shares_one_fixed_budget() {
    let start = Instant::now();
    let mut alone = SendRate::new(false);
    alone.screen(true);
    assert_eq!(
        alone.decide(start, Measured::default()).screen,
        Some(VideoTarget::Send {
            size: None,
            frames_per_second: Some(FIXED_SCREEN_FRAMES_PER_SECOND),
            bitrate_bps: FIXED_VIDEO_BPS,
        })
    );

    let mut both = SendRate::new(false);
    both.camera(Some(HD));
    both.screen(true);
    let targets = both.decide(start, Measured::default());
    let (screen, camera) = (bitrate(targets.screen), bitrate(targets.camera));
    assert_eq!(height(targets.camera), Some(360));
    assert_eq!(frames(targets.screen), Some(FIXED_SCREEN_FRAMES_PER_SECOND));
    assert_eq!(
        screen.zip(camera).map(|(screen, camera)| screen + camera),
        Some(FIXED_VIDEO_BPS)
    );
}

#[test]
fn a_screen_that_stops_gives_its_share_back_to_the_camera() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(estimate_for(1_800_000), true);
    assert_eq!(
        height(owner.decide(now, Measured::default()).camera),
        Some(180)
    );
    owner.screen(false);
    let alone = hold(
        &mut owner,
        &mut now,
        Duration::from_secs(20),
        Measured::default(),
    );
    assert_eq!(alone.screen, None);
    assert_eq!(height(alone.camera), Some(720));
}

#[test]
fn a_camera_suspended_beside_the_screen_comes_back_once_the_budget_does() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(estimate_for(1_000_000), true);
    assert_eq!(
        height(owner.decide(now, Measured::default()).camera),
        Some(180)
    );
    // A dip suspends the camera; the screen keeps its 15 frames a second.
    owner.estimate(estimate_for(650_000));
    let dipped = hold(
        &mut owner,
        &mut now,
        Duration::from_secs(1),
        Measured::default(),
    );
    assert_eq!(dipped.camera, Some(VideoTarget::Suspended));
    // Back to 1.3 Mb/s, not enough for the screen's 30: the screen leaves the camera what it
    // needs to send again, and it does.
    owner.estimate(estimate_for(1_300_000));
    let back = hold(
        &mut owner,
        &mut now,
        Duration::from_secs(5),
        Measured::default(),
    );
    assert_eq!(frames(back.screen), Some(15));
    assert_eq!(height(back.camera), Some(180));
}

#[test]
fn a_suspended_screen_never_tries_again_at_a_sending_cameras_cost() {
    let start = Instant::now();
    let mut now = start;
    // 230 kb/s: the camera's lowest step fits, the screen's doesn't.
    let mut owner = owner(estimate_for(230_000), true);
    for _ in 0..240 {
        let targets = owner.decide(now, Measured::default());
        assert_eq!(targets.screen, Some(VideoTarget::Suspended));
        assert_eq!(
            height(targets.camera),
            Some(180),
            "the camera keeps sending"
        );
        now += Duration::from_millis(500);
    }
}

#[test]
fn a_screen_starts_on_what_leaves_the_camera_its_floor() {
    let start = Instant::now();
    let mut owner = SendRate::new(true);
    owner.estimate(estimate_for(1_300_000));
    owner.camera(Some(HD));
    owner.screen(true);
    // 1.3 Mb/s covers 30 frames a second alone, not beside the camera's floor: 15.
    let targets = owner.decide(start, Measured::default());
    assert_eq!(frames(targets.screen), Some(15));
    assert_ne!(targets.camera, Some(VideoTarget::Suspended));
}
