//! Picture in picture keeps a talker's camera received a while after they stop (`alone_tiles`),
//! and lets it go when that window ends, by a wake of its own, with the call's controls above
//! the account as with the floating pill.

use papo_sdk_ui::RECENT_TALKER_WINDOW;
use rune::Runtime;
use std::cell::Cell;

use super::call_camera::{post, with_camera};
use super::call_video_interest::{
    call_view, camera, expect_interest, fake_now, screen, set_clock_ms, video_commands,
};
use super::calls::{open_hangout, sent};
use super::composer::channel_id;
use super::navigation::click;
use super::{FRAME_S, Shell};
use crate::channel_pane::channel_key;
use crate::shell::SettingChoice;
use crate::voice_settings::CallControls;

/// The window's clock now, in seconds.
fn clock_s(rt: &mut Runtime<Shell>) -> f64 {
    let clock = Cell::new(0.0);
    rt.update(|_, tx| clock.set(tx.clock()));
    clock.get()
}

#[test]
fn picture_in_picture_lets_a_recent_talker_s_camera_go_on_its_own_wake() {
    set_clock_ms(20_000);
    let (mut rt, mut inbox) = with_camera(true);
    rt.state.instants = fake_now;
    rt.update(|shell, tx| {
        shell.settings_chosen(SettingChoice::CallControls(CallControls::AboveAccount), tx);
    });
    open_hangout(&mut rt);
    // Person 2 shares; persons 2 and 3 have their cameras on.
    post(
        &mut rt,
        call_view(7, false, &[2, 3], &[2, 3], &[2], &[], &[]),
    );
    // Elsewhere: picture in picture on 2's screen.
    click(&mut rt, &channel_key(&channel_id(1)));
    rt.frame(FRAME_S);
    assert!(
        rt.find(crate::shell::call_floating::FLOATING_VIDEO_KEY)
            .is_some()
    );
    sent(&mut inbox);
    // 3 talks, then stops: their camera is kept a while (the ring goes after its hold).
    set_clock_ms(21_000);
    post(
        &mut rt,
        call_view(7, false, &[2, 3], &[2, 3], &[2], &[], &[3]),
    );
    expect_interest(&video_commands(&mut inbox), &[screen(2), camera(3)]);
    set_clock_ms(22_000);
    post(
        &mut rt,
        call_view(7, false, &[2, 3], &[2, 3], &[2], &[], &[]),
    );
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    assert!(
        video_commands(&mut inbox).is_empty(),
        "kept as the recent talker"
    );
    // Only the window's own wakes from here, the clocks kept together: the camera goes when the
    // recent window ends, 8 s after the stop.
    let window_ms = u64::try_from(RECENT_TALKER_WINDOW.as_millis()).expect("seconds");
    let woken_ms = follow_wakes(&mut rt, 22_000, 22_000 + window_ms + 1_000);
    let end_ms = 22_000 + window_ms;
    assert!(
        woken_ms.iter().any(|&at| at.abs_diff(end_ms) <= 100),
        "{woken_ms:?}"
    );
    expect_interest(&video_commands(&mut inbox), &[screen(2)]);
}

/// Steps the window from `from_ms` on its own wakes only, the shell's clock kept with the
/// window's, until the next is past `until_ms`; returns when each came, in the shell's
/// milliseconds.
fn follow_wakes(rt: &mut Runtime<Shell>, from_ms: u64, until_ms: u64) -> Vec<u64> {
    let start_s = clock_s(rt);
    let mut woken = Vec::new();
    while let Some(wake_s) = rt.wake_deadline() {
        let now_s = clock_s(rt);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few seconds of test clock"
        )]
        let at_ms = from_ms + ((wake_s - start_s) * 1000.0).round() as u64;
        if at_ms > until_ms {
            break;
        }
        set_clock_ms(at_ms);
        rt.frame((wake_s - now_s).max(0.0));
        woken.push(at_ms);
    }
    woken
}
