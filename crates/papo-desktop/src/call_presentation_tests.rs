//! The call's presentation: video or the stage here, the stage shrunk, the call viewer's
//! controls and picture, and a new call starting over.

use super::*;
use crate::call::fixtures::me;
use crate::call_arrangement::CallLayout;

fn call(attempt: u64) -> (AccountId, CallAttemptId) {
    (me(), CallAttemptId::from_raw(attempt))
}

#[test]
fn video_and_the_stage_here_are_one_or_the_other() {
    let mut shown = Presentation::default();
    shown.observe(Some(call(1)));
    shown.video_pressed();
    assert_eq!(shown.elsewhere(), Elsewhere::Video);
    shown.show(Elsewhere::Here);
    assert_eq!(shown.elsewhere(), Elsewhere::Here, "Here hides the video");
    shown.video_pressed();
    assert_eq!(shown.elsewhere(), Elsewhere::Video, "Video swaps back");
    shown.video_pressed();
    assert_eq!(shown.elsewhere(), Elsewhere::Pill);
}

#[test]
fn the_video_follows_you_off_a_stage_you_were_watching() {
    let mut shown = Presentation::default();
    shown.observe(Some(call(1)));
    shown.left_stage(false, Elsewhere::Video);
    assert_eq!(
        shown.elsewhere(),
        Elsewhere::Pill,
        "voice only: nothing follows"
    );
    shown.left_stage(true, Elsewhere::Video);
    assert_eq!(shown.elsewhere(), Elsewhere::Video);
    shown.show(Elsewhere::Here);
    shown.left_stage(true, Elsewhere::Video);
    assert_eq!(shown.elsewhere(), Elsewhere::Here, "your choice stays");
}

#[test]
fn a_new_call_starts_over() {
    let mut shown = Presentation::default();
    shown.observe(Some(call(1)));
    shown.video_pressed();
    shown.shrink_pressed();
    assert_eq!(shown.observe(Some(call(2))), None);
    assert_eq!(
        shown,
        Presentation {
            call: Some(call(2)),
            ..Presentation::default()
        }
    );
}

#[test]
fn shrinking_gives_the_chat_back() {
    let mut shown = Presentation::default();
    shown.chat_pressed();
    assert!(shown.chat_hidden());
    shown.shrink_pressed();
    assert!(shown.shrunk() && !shown.chat_hidden());
}

#[test]
fn the_viewer_s_controls_fade_after_a_still_pointer_and_come_back_with_it() {
    let mut shown = Presentation::default();
    shown.observe(Some(call(1)));
    shown.open_viewer(None, CallLayout::default(), "from".to_owned(), 10.0);
    assert_eq!(shown.viewer_rest(12.0), (false, Some(13.0)));
    assert_eq!(shown.viewer_rest(13.0), (true, None));
    assert!(!shown.viewer().is_some_and(CallViewer::controls_shown));
    assert!(shown.viewer_stirred(20.0), "they come back");
    assert!(shown.viewer().is_some_and(CallViewer::controls_shown));
    assert!(!shown.viewer_stirred(21.0));
    assert_eq!(shown.viewer_rest(23.5), (false, Some(24.0)));
}

#[test]
fn a_new_call_closes_the_viewer_and_says_so() {
    let mut shown = Presentation::default();
    shown.observe(Some(call(1)));
    shown.open_viewer(None, CallLayout::default(), "from".to_owned(), 0.0);
    shown.set_viewer_full_screen(true);
    let closed = shown.observe(None).expect("the viewer it closed");
    assert!(closed.entered_full_screen);
    assert!(shown.viewer().is_none());
}

#[test]
fn the_viewer_s_controls_stay_under_the_keyboard() {
    let mut shown = Presentation::default();
    shown.observe(Some(call(1)));
    shown.open_viewer(None, CallLayout::default(), "from".to_owned(), 0.0);
    shown.viewer_controls_focused(true, 0.0);
    assert_eq!(shown.viewer_rest(100.0), (false, None));
    shown.viewer_controls_focused(false, 100.0);
    assert_eq!(shown.viewer_rest(103.0), (true, None));
}

#[test]
fn a_viewed_picture_that_leaves_gives_the_grid_for_good() {
    let mut shown = Presentation::default();
    shown.observe(Some(call(1)));
    let screen = TileKey::screen(crate::call::fixtures::user(2));
    shown.open_viewer(Some(screen), CallLayout::default(), "from".to_owned(), 0.0);
    shown.viewer_lost(&[screen]);
    assert_eq!(shown.viewer().and_then(|viewer| viewer.tile), Some(screen));
    shown.viewer_lost(&[]);
    assert_eq!(shown.viewer().and_then(|viewer| viewer.tile), None);
}

#[test]
fn a_picture_asked_for_is_shown_whatever_grid_was_saved() {
    let mut shown = Presentation::default();
    shown.observe(Some(call(1)));
    let tile = TileKey::camera(crate::call::fixtures::user(2));
    shown.open_viewer(Some(tile), CallLayout::Grid, "from".to_owned(), 0.0);
    let viewer = shown.viewer().expect("open");
    assert_eq!(
        (viewer.tile, viewer.layout),
        (Some(tile), CallLayout::Automatic)
    );
}
