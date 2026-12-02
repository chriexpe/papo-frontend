//! The send-rate owner's camera policy, step by step on explicit times (`send_rate.rs`).

use super::*;
use std::time::Duration;

impl SendRate {
    /// The camera's target alone, its encoder having put out `encoded_bps`.
    fn update(&mut self, now: Instant, encoded_bps: Option<u32>) -> Option<VideoTarget> {
        let measured = Measured {
            camera_bps: encoded_bps,
            screen_bps: None,
        };
        self.decide(now, measured).camera
    }
}

/// The camera sending at `size` and `bitrate_bps`, at its own frame rate.
fn sent(size: Size, bitrate_bps: u32) -> VideoTarget {
    VideoTarget::Send {
        size: Some(size),
        frames_per_second: None,
        bitrate_bps,
    }
}

const HD: Size = Size {
    width_px: 1280,
    height_px: 720,
};

fn size(width_px: u32, height_px: u32) -> Size {
    Size {
        width_px,
        height_px,
    }
}

/// An owner with an estimator, the camera sending `source`, the estimate at `estimate_bps`.
fn owner(source: Size, estimate_bps: u32) -> SendRate {
    let mut owner = SendRate::new(true);
    owner.estimate(estimate_bps);
    owner.camera(Some(source));
    owner
}

/// The camera's budget for an estimate: voice first, then video's headers.
fn budget(estimate_bps: u32) -> u32 {
    bps(f64::from(estimate_bps - VOICE_RESERVE_BPS) * VIDEO_PAYLOAD_SHARE)
}

fn height(target: Option<VideoTarget>) -> Option<u32> {
    match target? {
        VideoTarget::Send { size, .. } => size.map(|size| size.height_px),
        VideoTarget::Suspended => None,
    }
}

/// Feeds `estimate_bps` every 500 ms for `span`, returning the last target.
fn hold(
    owner: &mut SendRate,
    now: &mut Instant,
    span: Duration,
    estimate_bps: u32,
) -> Option<VideoTarget> {
    owner.estimate(estimate_bps);
    let until = *now + span;
    let mut target = owner.update(*now, None);
    while *now < until {
        *now += Duration::from_millis(500);
        target = owner.update(*now, None);
    }
    target
}

#[test]
fn voice_is_set_aside_before_the_camera_gets_anything() {
    assert_eq!(VOICE_RESERVE_BPS, 77_600);
    let start = Instant::now();
    let mut owner = owner(HD, 1_000_000);
    // 1 Mb/s leaves 867 kb/s for video: 540p, at all of it.
    assert_eq!(
        owner.update(start, None),
        Some(sent(size(960, 540), budget(1_000_000)))
    );
}

#[test]
fn a_falling_budget_steps_down_at_once_as_far_as_needed_then_suspends() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 3_000_000);
    assert_eq!(height(owner.update(now, None)), Some(720));
    // 400 kb/s: 303 kb/s for video, below 360p's minimum: straight to 180p.
    now += Duration::from_millis(100);
    owner.estimate(400_000);
    assert_eq!(
        owner.update(now, None),
        Some(sent(size(320, 180), budget(400_000)))
    );
    // Below what 180p needs: the camera stops sending, voice keeps its share.
    owner.estimate(180_000);
    assert_eq!(owner.update(now, None), Some(VideoTarget::Suspended));
}

#[test]
fn steps_up_are_one_at_a_time_after_the_budget_allowed_them_for_five_seconds() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 300_000);
    assert_eq!(height(owner.update(now, None)), Some(180));
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(4_500),
            3_000_000
        )),
        Some(180)
    );
    let mut heights = Vec::new();
    for _ in 0..4 {
        heights.push(height(hold(
            &mut owner,
            &mut now,
            Duration::from_secs(5),
            3_000_000,
        )));
    }
    assert_eq!(heights, [Some(360), Some(540), Some(720), Some(720)]);
}

#[test]
fn an_encoder_that_keeps_overshooting_is_stepped_down_and_at_the_bottom_stops() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 1_000_000);
    let Some(VideoTarget::Send { bitrate_bps, .. }) = owner.update(now, None) else {
        panic!("sending");
    };
    let over = Some(bitrate_bps * 2);
    // A brief excess changes nothing; four seconds of it (from the first excess, at 0.5 s)
    // steps down.
    for _ in 0..8 {
        now += Duration::from_millis(500);
        assert_eq!(height(owner.update(now, over)), Some(540));
    }
    now += Duration::from_millis(500);
    assert_eq!(height(owner.update(now, over)), Some(360));
    // At the lowest step, an encoder that can't meet its budget stops sending.
    owner.estimate(300_000);
    assert_eq!(height(owner.update(now, None)), Some(180));
    for _ in 0..9 {
        now += Duration::from_millis(500);
        owner.update(now, Some(budget(300_000) * 2));
    }
    assert_eq!(owner.update(now, None), Some(VideoTarget::Suspended));
}

#[test]
fn without_an_estimator_the_camera_sends_at_a_fixed_conservative_rate() {
    let start = Instant::now();
    let mut owner = SendRate::new(false);
    owner.estimate(100_000);
    owner.camera(Some(HD));
    let fixed = Some(sent(size(640, 360), FIXED_BPS));
    assert_eq!(owner.update(start, None), fixed);
    assert_eq!(
        owner.update(start + Duration::from_secs(60), Some(FIXED_BPS * 3)),
        fixed
    );
}

#[test]
fn the_ladder_never_goes_above_the_source() {
    let at = |source| {
        camera_rungs(source)
            .iter()
            .filter_map(|rung| rung.size)
            .collect::<Vec<_>>()
    };
    assert_eq!(at(size(640, 360)), [size(640, 360), size(320, 180)]);
    assert_eq!(at(size(640, 480)), [size(480, 360), size(240, 180)]);
    assert_eq!(at(size(160, 120)), [size(160, 120)]);
}

#[test]
fn nothing_is_decided_for_a_camera_that_is_not_sending() {
    let start = Instant::now();
    let mut owner = owner(HD, 1_000_000);
    owner.camera(None);
    assert_eq!(owner.update(start, None), None);
}

#[test]
fn a_new_step_starts_at_what_allowed_it_then_follows_the_budget() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 600_000);
    assert_eq!(height(owner.update(now, None)), Some(360));
    // 3 Mb/s for 5 s: up to 540p, at 1.2 × its minimum while it settles; 5 s more, up to 720p,
    // settling the same way.
    let stepped = hold(&mut owner, &mut now, Duration::from_secs(5), 3_000_000);
    assert_eq!(stepped, Some(sent(size(960, 540), 840_000)));
    let settled = hold(&mut owner, &mut now, Duration::from_secs(5), 3_000_000);
    assert_eq!(settled, Some(sent(size(1280, 720), 1_440_000)));
}

#[test]
fn an_encoder_exceeding_a_capped_target_within_its_budget_keeps_sending() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = SendRate::new(true);
    owner.estimate(3_000_000);
    owner.camera(Some(HD));
    // An encoder putting out twice its target: 720p's 2.5 Mb/s cap is exceeded far past the
    // link, so it steps down once; 540p's rate, doubled, the link carries.
    let mut target = owner.update(now, None);
    for _ in 0..240 {
        now += Duration::from_millis(500);
        let encoded = match target {
            Some(VideoTarget::Send { bitrate_bps, .. }) => Some(bitrate_bps * 2),
            _ => None,
        };
        target = owner.update(now, encoded);
        assert_ne!(
            target,
            Some(VideoTarget::Suspended),
            "suspended on a free link"
        );
    }
}

/// The publisher's estimates in the openh264 run that failed on 2026-12-01 (one of six), every
/// quarter second from its first video: the owner steps down as each arrives and, below the
/// lowest step's floor, suspends. Whether a first publication is sent anyway is the camera's
/// rule (never suspended before its first publication), not the owner's.
#[test]
fn a_start_up_collapse_below_the_floor_suspends_within_two_seconds() {
    let start = Instant::now();
    let mut owner = owner(HD, crate::bandwidth_estimate::START_BPS);
    let estimates = [
        1_015_000, 605_000, 468_000, 364_000, 291_000, 236_000, 192_000,
    ];
    let mut heights = Vec::new();
    for (quarter, estimate) in (1u32..).zip(estimates) {
        owner.estimate(estimate);
        heights.push(height(
            owner.update(start + Duration::from_millis(250) * quarter, None),
        ));
    }
    assert_eq!(
        heights,
        [
            Some(540),
            Some(360),
            Some(360),
            Some(180),
            Some(180),
            Some(180),
            None
        ]
    );
}

/// An answer that left out the feedback: the camera planned at the estimator's start drops to
/// the fixed step and rate, and later estimates change nothing.
#[test]
fn without_feedback_after_all_the_camera_falls_back_to_the_fixed_rate() {
    let start = Instant::now();
    let mut owner = owner(HD, crate::bandwidth_estimate::START_BPS);
    assert_eq!(height(owner.update(start, None)), Some(540));
    owner.fixed();
    let fixed = Some(sent(size(640, 360), FIXED_BPS));
    assert_eq!(owner.update(start, None), fixed);
    owner.estimate(3_000_000);
    assert_eq!(owner.update(start + Duration::from_secs(60), None), fixed);
}

#[path = "send_rate_backoff_tests.rs"]
mod backoff;
