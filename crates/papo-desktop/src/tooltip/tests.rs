//! The tooltip's timing: it waits out its delay, one control at a time, and goes when the
//! pointer leaves, on a dismissal, and never comes back without the pointer coming again.

use super::{Tip, Tooltips};
use crate::design::HINT_DELAY_S;

fn tip(anchor: &str) -> Tip {
    Tip::said(anchor, format!("{anchor} words"), &[])
}

fn shown(tooltips: &Tooltips) -> Option<&str> {
    tooltips.shown().map(|tip| tip.anchor.as_str())
}

#[test]
fn it_shows_once_the_pointer_rests_its_delay_and_goes_when_it_leaves() {
    let mut tooltips = Tooltips::default();
    let change = tooltips.hovered(tip("attach"), true, 10.0);
    assert!(!change.shown_or_gone);
    assert_eq!(change.wake_s, Some(10.0 + HINT_DELAY_S));
    assert!(!tooltips.tick(10.0 + HINT_DELAY_S / 2.0), "not yet");
    assert_eq!(shown(&tooltips), None);
    assert!(tooltips.tick(10.0 + HINT_DELAY_S));
    assert_eq!(shown(&tooltips), Some("attach"));
    assert!(tooltips.hovered(tip("attach"), false, 11.0).shown_or_gone);
    assert_eq!(shown(&tooltips), None);
}

#[test]
fn another_control_waits_its_own_delay_and_the_last_one_s_leave_is_ignored() {
    let mut tooltips = Tooltips::default();
    tooltips.hovered(tip("attach"), true, 0.0);
    tooltips.tick(HINT_DELAY_S);
    assert_eq!(shown(&tooltips), Some("attach"));
    // The pointer comes onto the next control before leaving the first.
    let next = tooltips.hovered(tip("record"), true, 1.0);
    assert!(next.shown_or_gone, "the first one's goes");
    assert_eq!(next.wake_s, Some(1.0 + HINT_DELAY_S));
    assert!(!tooltips.hovered(tip("attach"), false, 1.0).shown_or_gone);
    tooltips.tick(1.0 + HINT_DELAY_S);
    assert_eq!(shown(&tooltips), Some("record"));
}

#[test]
fn a_dismissal_hides_it_or_cancels_its_wait_until_the_pointer_comes_again() {
    let mut tooltips = Tooltips::default();
    tooltips.hovered(tip("attach"), true, 0.0);
    tooltips.tick(HINT_DELAY_S);
    assert!(tooltips.dismissed(1.0), "it was showing");
    assert_eq!(shown(&tooltips), None);
    assert!(tooltips.tick(1.1), "the next tick draws it gone");
    assert!(!tooltips.tick(5.0), "resting on stays dismissed");
    // Dismissed while waiting: it never shows.
    tooltips.hovered(tip("attach"), false, 6.0);
    tooltips.hovered(tip("attach"), true, 7.0);
    assert!(!tooltips.dismissed(7.1));
    assert!(!tooltips.tick(7.0 + HINT_DELAY_S));
    assert_eq!(shown(&tooltips), None);
    // Leaving and coming back waits again.
    tooltips.hovered(tip("attach"), false, 8.0);
    tooltips.hovered(tip("attach"), true, 9.0);
    assert!(tooltips.tick(9.0 + HINT_DELAY_S));
    assert_eq!(shown(&tooltips), Some("attach"));
}

#[test]
fn with_nothing_under_the_pointer_a_dismissal_changes_nothing() {
    let mut tooltips = Tooltips::default();
    assert!(!tooltips.dismissed(0.0));
    assert!(!tooltips.tick(10.0));
}
