//! How a call's ending reads on the pill and the stage, the retry it offers (only where Join
//! would show), what puts it away (its own attempt's ✕, Try again or Rejoin, moving on), and
//! what Rejoin joins.

use std::time::Instant;

use papo_sdk::{CallEndReason, CallPhase, LocalAudio};
use papo_sdk_ui::VoiceCapability;

use super::super::fixtures::{account_view, active, channel, ended, me, member};
use super::super::pill::{Pill, PillEnding};
use super::super::{CallState, Effect, Ending, Event, Retry, Setback};
use super::{effects, with_room};

fn ending_pill(state: &CallState) -> PillEnding {
    match state.pill(None) {
        Some(Pill::Ended(ending)) => ending,
        other => panic!("expected an ending's pill, got {other:?}"),
    }
}

#[test]
fn an_ending_reads_by_its_reason_and_offers_a_retry_only_where_join_would_show() {
    let t0 = Instant::now();
    for (reason, access, said, retry) in [
        (
            CallEndReason::LocalLeave,
            VoiceCapability::Allowed,
            Ending::Left,
            Some(Retry::Rejoin),
        ),
        (
            CallEndReason::JoinTimeout,
            VoiceCapability::Allowed,
            Ending::Setback(Setback::Failed),
            Some(Retry::TryAgain),
        ),
        (
            CallEndReason::ConnectionLost,
            VoiceCapability::Allowed,
            Ending::Setback(Setback::Lost),
            Some(Retry::Rejoin),
        ),
        // Still offline: nothing to rejoin yet.
        (
            CallEndReason::ConnectionLost,
            VoiceCapability::Unknown,
            Ending::Setback(Setback::Lost),
            None,
        ),
        (
            CallEndReason::ServerRemoved,
            VoiceCapability::Allowed,
            Ending::Setback(Setback::Removed),
            None,
        ),
        (
            CallEndReason::RoomClosed,
            VoiceCapability::Denied,
            Ending::Setback(Setback::Closed),
            None,
        ),
        (
            CallEndReason::PermissionUnknown,
            VoiceCapability::Unknown,
            Ending::Setback(Setback::AccessChanged),
            None,
        ),
    ] {
        let mut state = CallState::new(true, t0);
        let view = account_view(
            &[(channel(1), vec![member(2, false, false)])],
            &[(channel(1), access)],
        );
        state.step(Event::AccountPosted(me(), Some(view)), t0);
        state.step(
            Event::ClientPosted(Some(ended(me(), 7, channel(1), reason))),
            t0,
        );
        let pill = ending_pill(&state);
        assert_eq!(
            (pill.ending, pill.retry),
            (said, retry),
            "{reason:?} with {access:?}"
        );
    }
    for quiet in [
        CallEndReason::HostTerminated,
        CallEndReason::Switched,
        CallEndReason::AccountRemoved,
        CallEndReason::LoggedOut,
        CallEndReason::Shutdown,
    ] {
        let mut state = with_room(t0);
        state.step(
            Event::ClientPosted(Some(ended(me(), 7, channel(1), quiet))),
            t0,
        );
        assert_eq!(state.pill(None), None, "{quiet:?} says nothing");
    }
}

#[test]
fn dismissing_an_ending_puts_away_that_attempt_s_only_on_the_pill_and_the_stage() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(
        Event::ClientPosted(Some(ended(
            me(),
            7,
            channel(1),
            CallEndReason::ConnectionLost,
        ))),
        t0,
    );
    // An earlier attempt's ✕ does nothing.
    state.step(
        Event::EndingDismissed {
            account: me(),
            attempt: papo_sdk::CallAttemptId::from_raw(6),
        },
        t0,
    );
    assert!(state.pill(None).is_some());
    state.step(
        Event::EndingDismissed {
            account: me(),
            attempt: papo_sdk::CallAttemptId::from_raw(7),
        },
        t0,
    );
    assert_eq!(state.pill(None), None);
    assert!(matches!(
        state.stage(me(), channel(1)),
        super::super::shown::Stage::Outside { setback: None, .. }
    ));
    // The next attempt's ending shows again.
    state.step(
        Event::ClientPosted(Some(ended(
            me(),
            8,
            channel(1),
            CallEndReason::ConnectionLost,
        ))),
        t0,
    );
    assert!(state.pill(None).is_some());
}

#[test]
fn moving_on_puts_away_you_left_and_an_ending_seen_on_its_stage() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(
        Event::ClientPosted(Some(ended(me(), 7, channel(1), CallEndReason::LocalLeave))),
        t0,
    );
    state.step(
        Event::MovedOn {
            from: Some((me(), channel(2))),
        },
        t0,
    );
    assert_eq!(state.pill(None), None, "you left: until you move on");

    let mut state = with_room(t0);
    let lost = ended(me(), 7, channel(1), CallEndReason::ConnectionLost);
    state.step(Event::ClientPosted(Some(lost)), t0);
    state.step(
        Event::MovedOn {
            from: Some((me(), channel(2))),
        },
        t0,
    );
    assert!(state.pill(None).is_some(), "not seen yet: it stays until ✕");
    state.step(
        Event::MovedOn {
            from: Some((me(), channel(1))),
        },
        t0,
    );
    assert_eq!(state.pill(None), None, "seen on its stage");
}

#[test]
fn rejoin_joins_the_same_call_with_the_microphone_as_it_was() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    let call = active(
        me(),
        7,
        channel(1),
        CallPhase::Connected,
        LocalAudio::MicOff,
        &[2],
        &[],
    );
    state.step(Event::ClientPosted(Some(call)), t0);
    state.step(
        Event::ClientPosted(Some(ended(
            me(),
            7,
            channel(1),
            CallEndReason::ConnectionLost,
        ))),
        t0,
    );
    let other = papo_sdk::CallAttemptId::from_raw(6);
    assert_eq!(
        effects(
            &mut state,
            Event::RetryPressed {
                account: me(),
                attempt: other
            },
            t0
        ),
        []
    );
    let attempt = papo_sdk::CallAttemptId::from_raw(7);
    let sent = effects(
        &mut state,
        Event::RetryPressed {
            account: me(),
            attempt,
        },
        t0,
    );
    let [
        Effect::Join {
            account,
            channel: joined,
            settings,
            ..
        },
    ] = sent.as_slice()
    else {
        panic!("expected one Join, got {sent:?}");
    };
    assert_eq!((*account, *joined), (me(), channel(1)));
    assert_eq!(settings.audio, LocalAudio::MicOff);
    assert!(!settings.camera_on);
    // Refused before any call starts: the ending and its Rejoin stay where they were.
    state.step(
        Event::JoinAnswered {
            join: 1,
            result: Err(papo_sdk::CallError::Offline),
        },
        t0,
    );
    assert!(matches!(
        state.pill(None),
        Some(Pill::Ended(PillEnding {
            retry: Some(Retry::Rejoin),
            ..
        }))
    ));
}

#[test]
fn no_retry_where_joining_is_not_allowed() {
    let t0 = Instant::now();
    let mut state = CallState::new(true, t0);
    let view = account_view(&[], &[(channel(1), VoiceCapability::Denied)]);
    state.step(Event::AccountPosted(me(), Some(view)), t0);
    state.step(
        Event::ClientPosted(Some(ended(me(), 7, channel(1), CallEndReason::LocalLeave))),
        t0,
    );
    let attempt = papo_sdk::CallAttemptId::from_raw(7);
    assert_eq!(
        effects(
            &mut state,
            Event::RetryPressed {
                account: me(),
                attempt
            },
            t0
        ),
        []
    );
}

#[test]
fn an_ending_this_build_does_not_know_is_said_as_a_failure_with_rejoin() {
    // Every reason the SDK has today is read; a new one lands in the generic failure.
    assert!(Setback::Unexpected.failed());
    assert_eq!(Setback::Unexpected.retry(), Some(Retry::Rejoin));
    assert_eq!(
        Ending::Setback(Setback::Unexpected).retry(),
        Some(Retry::Rejoin)
    );
}
