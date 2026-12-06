//! The owner's backoff: how sending again and stepping up wait longer after attempts that had
//! to be undone (`send_rate.rs`), on the helpers of `send_rate_tests.rs`.

use super::*;

#[test]
fn sending_again_waits_for_a_margin_held_a_while_and_starts_at_the_lowest_step() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 1_000_000);
    owner.estimate(150_000);
    assert_eq!(owner.update(now, None), Some(VideoTarget::Suspended));
    // With the margin: not before 3 s, then 180p even though far more is available.
    assert_eq!(
        hold(
            &mut owner,
            &mut now,
            Duration::from_millis(2_500),
            3_000_000
        ),
        Some(VideoTarget::Suspended)
    );
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(500),
            3_000_000
        )),
        Some(180)
    );
}

#[test]
fn a_suspended_camera_tries_again_without_the_estimate_and_backs_off_when_it_fails() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 1_000_000);
    owner.estimate(150_000);
    assert_eq!(owner.update(now, None), Some(VideoTarget::Suspended));
    // The estimate stays low; after two resume holds (6 s) the camera tries its lowest step.
    assert_eq!(
        hold(&mut owner, &mut now, Duration::from_millis(5_500), 150_000),
        Some(VideoTarget::Suspended)
    );
    assert_eq!(
        hold(&mut owner, &mut now, Duration::from_millis(500), 150_000),
        Some(sent(size(320, 180), 120_000))
    );
    // The try gets its 5 s; the estimate didn't grow, so it ends there and the next waits 12 s.
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(4_500),
            150_000
        )),
        Some(180)
    );
    assert_eq!(
        hold(&mut owner, &mut now, Duration::from_millis(500), 150_000),
        Some(VideoTarget::Suspended)
    );
    assert_eq!(
        hold(&mut owner, &mut now, Duration::from_millis(11_500), 150_000),
        Some(VideoTarget::Suspended)
    );
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(500),
            150_000
        )),
        Some(180)
    );
}

#[test]
fn a_step_up_undone_soon_after_doubles_the_wait_for_the_next() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 1_000_000);
    assert_eq!(height(owner.update(now, None)), Some(540));
    // Up to 720p after 5 s, back down 2 s later.
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_secs(5),
            2_000_000
        )),
        Some(720)
    );
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_secs(2),
            1_000_000
        )),
        Some(540)
    );
    // Now 10 s: still 540p at 9.5 s, 720p at 10.
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(9_500),
            2_000_000
        )),
        Some(540)
    );
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(500),
            2_000_000
        )),
        Some(720)
    );
}

#[test]
fn sending_again_too_soon_backs_off_resumes_but_not_steps_up() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 150_000);
    assert_eq!(owner.update(now, None), Some(VideoTarget::Suspended));
    // Back after 3 s, suspended again once its 5 s are up: the next resume waits 6 s.
    assert_eq!(
        height(hold(&mut owner, &mut now, Duration::from_secs(3), 300_000)),
        Some(180)
    );
    assert_eq!(
        hold(&mut owner, &mut now, Duration::from_secs(5), 150_000),
        Some(VideoTarget::Suspended)
    );
    assert_eq!(
        hold(&mut owner, &mut now, Duration::from_millis(5_500), 300_000),
        Some(VideoTarget::Suspended)
    );
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(500),
            300_000
        )),
        Some(180)
    );
    // Steps up still take their usual 5 s.
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(4_500),
            3_000_000
        )),
        Some(180)
    );
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(500),
            3_000_000
        )),
        Some(360)
    );
}

#[test]
fn several_steps_down_after_one_step_up_count_once() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 1_000_000);
    assert_eq!(height(owner.update(now, None)), Some(540));
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_secs(5),
            2_000_000
        )),
        Some(720)
    );
    // Straight down three steps right after: the next step up waits 10 s, not 40.
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(500),
            1_000_000
        )),
        Some(540)
    );
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(500),
            600_000
        )),
        Some(360)
    );
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(500),
            300_000
        )),
        Some(180)
    );
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(9_500),
            600_000
        )),
        Some(180)
    );
    assert_eq!(
        height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(500),
            600_000
        )),
        Some(360)
    );
}

/// A camera sent again, then stepped up, is suspended at once when the budget collapses: the
/// grace that lets sending again outlast a low estimate is for the lowest step it starts at,
/// not for the steps above.
#[test]
fn the_grace_of_sending_again_doesnt_cover_a_later_step_up() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 300_000);
    assert_eq!(
        height(hold(&mut owner, &mut now, Duration::from_secs(1), 100_000)),
        None
    );
    assert_eq!(
        height(hold(&mut owner, &mut now, Duration::from_secs(4), 400_000)),
        Some(180)
    );
    let mut stepped_up = None;
    for _ in 0..40 {
        if height(hold(
            &mut owner,
            &mut now,
            Duration::from_millis(500),
            600_000,
        )) == Some(360)
        {
            stepped_up = Some(now);
            break;
        }
    }
    assert!(stepped_up.is_some(), "never stepped up");
    owner.estimate(100_000);
    now += Duration::from_millis(500);
    assert_eq!(
        height(owner.update(now, None)),
        None,
        "held 360p on a collapsed budget"
    );
}

/// Each step up undone soon after doubles the wait for the next, up to 40 s; a link that can't
/// hold the step settles at trying it every 40 s, not every 30.
#[test]
fn the_wait_for_a_step_up_undone_each_time_reaches_forty_seconds() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 1_000_000);
    assert_eq!(height(owner.update(now, None)), Some(540));
    let mut waits_s = Vec::new();
    for _ in 0..5 {
        let since = now;
        owner.estimate(2_000_000);
        while height(owner.update(now, None)) != Some(720) {
            now += Duration::from_millis(500);
            assert!(
                now.duration_since(since) < Duration::from_secs(60),
                "never stepped up"
            );
        }
        waits_s.push(now.duration_since(since).as_secs());
        // Undone at once.
        owner.estimate(1_000_000);
        now += Duration::from_millis(500);
        assert_eq!(height(owner.update(now, None)), Some(540));
    }
    assert_eq!(waits_s, [5, 10, 20, 40, 40]);
}

/// Repeated failed probes while suspended cap at 24 s instead of multiplying `UP_HOLD_MAX` into
/// an 80 s blackout after congestion clears.
#[test]
fn blind_probe_wait_caps_after_repeated_failed_probes() {
    let start = Instant::now();
    let mut now = start;
    let mut owner = owner(HD, 1_000_000);
    owner.estimate(150_000);
    assert_eq!(owner.update(now, None), Some(VideoTarget::Suspended));
    let mut waits_s = Vec::new();
    for _ in 0..4 {
        let suspended_at = now;
        while height(owner.update(now, None)).is_none() {
            now += Duration::from_millis(500);
            assert!(
                now.duration_since(suspended_at) <= Duration::from_secs(30),
                "probe wait exceeded cap"
            );
        }
        waits_s.push(now.duration_since(suspended_at).as_secs());
        // Probe fails once its 5 s settling window ends.
        assert_eq!(
            hold(&mut owner, &mut now, Duration::from_secs(5), 150_000),
            Some(VideoTarget::Suspended)
        );
    }
    assert_eq!(waits_s, [6, 12, 24, 24]);
}
