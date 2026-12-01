//! What a stage and the list show from the call state: setbacks after an ending, voice access,
//! talking rings over time, and a closed session.

use std::time::{Duration, Instant};

use papo_sdk::{CallEndReason, CallPhase, LocalAudio};
use papo_sdk_ui::{TALKING_RING_HOLD, VoiceCapability};

use super::super::fixtures::{account_view, active, channel, ended, me, member, user};
use super::super::shown::{Person, Stage};
use super::super::{CallState, Event, Setback};
use super::with_room;

#[test]
fn an_ending_says_its_setback_on_its_channel_and_nothing_after_leaving_or_switching() {
    let t0 = Instant::now();
    for (reason, said) in [
        (CallEndReason::RoomFull, Some(Setback::Full)),
        (CallEndReason::Forbidden, Some(Setback::CantJoin)),
        (CallEndReason::JoinTimeout, Some(Setback::Failed)),
        (CallEndReason::NegotiationFailed, Some(Setback::Failed)),
        (CallEndReason::ConnectionLost, Some(Setback::Lost)),
        (CallEndReason::ServerRemoved, Some(Setback::Removed)),
        (
            CallEndReason::PermissionUnknown,
            Some(Setback::AccessChanged),
        ),
        (CallEndReason::RoomClosed, Some(Setback::Closed)),
        (CallEndReason::LocalLeave, None),
        (CallEndReason::Switched, None),
        (CallEndReason::AccountRemoved, None),
        (CallEndReason::LoggedOut, None),
        (CallEndReason::Shutdown, None),
    ] {
        let mut state = with_room(t0);
        state.step(
            Event::ClientPosted(Some(ended(me(), 7, channel(1), reason))),
            t0,
        );
        let Stage::Outside { setback, .. } = state.stage(me(), channel(1)) else {
            panic!("not outside");
        };
        assert_eq!(setback, said, "{reason:?}");
    }
}

#[test]
fn without_connect_to_voice_join_is_left_out() {
    let t0 = Instant::now();
    let mut state = CallState::new(true, t0);
    let view = account_view(
        &[(channel(1), vec![member(2, false, false)])],
        &[(channel(1), VoiceCapability::Denied)],
    );
    state.step(Event::AccountPosted(me(), Some(view)), t0);
    assert!(matches!(
        state.stage(me(), channel(1)),
        Stage::Outside {
            join: None,
            setback: Some(Setback::CantJoin),
            ..
        }
    ));
    // Unknown (offline, reconciling): Join left out, nothing said.
    assert!(matches!(
        state.stage(me(), channel(9)),
        Stage::Outside {
            join: None,
            setback: None,
            ..
        }
    ));
}

#[test]
fn a_room_s_ring_holds_after_the_voice_and_the_state_says_when_to_look_again() {
    let t0 = Instant::now();
    let mut state = CallState::new(true, t0);
    let post = |talking| {
        Event::AccountPosted(
            me(),
            Some(account_view(
                &[(channel(1), vec![member(2, talking, false)])],
                &[(channel(1), VoiceCapability::Allowed)],
            )),
        )
    };
    let talking = |state: &CallState| state.people(me(), channel(1))[0].talking;
    state.step(post(true), t0);
    assert!(talking(&state));
    let stopped = t0 + Duration::from_millis(40);
    state.step(post(false), stopped);
    assert!(talking(&state), "held between words");
    let hold_end = stopped + TALKING_RING_HOLD;
    assert_eq!(state.next_change(Some(me()), false), Some(hold_end));
    assert_eq!(
        state.next_change(None, false),
        None,
        "not on screen: no wake"
    );
    state.step(Event::Tick, hold_end);
    assert!(!talking(&state));
}

#[test]
fn the_call_s_rings_come_from_its_own_talkers() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(
        Event::ClientPosted(Some(active(
            me(),
            7,
            channel(1),
            CallPhase::Connected,
            LocalAudio::Live,
            &[2, 3],
            &[3],
        ))),
        t0,
    );
    let people = state.people(me(), channel(1));
    let talking: Vec<_> = people
        .iter()
        .filter(|person| person.talking)
        .map(|person| person.user)
        .collect();
    assert_eq!(talking, [user(3)]);
    assert_eq!(state.call_server(), Some(me().server()));
}

#[test]
fn a_closed_session_forgets_its_rooms() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(Event::AccountPosted(me(), None), t0);
    assert_eq!(state.people(me(), channel(1)), Vec::<Person>::new());
    assert!(state.account(me()).is_none());
}
