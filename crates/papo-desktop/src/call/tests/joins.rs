//! Joining and leaving: Leave tied to the stage it was pressed on (the Join on its way there,
//! the attempt the SDK already answered, the call there), a Join elsewhere replacing the one on
//! its way, and endings or switches arriving before the answer.

use std::time::Instant;

use papo_sdk::{CallAttemptId, CallEndReason, CallError, CallPhase, LocalAudio};

use super::super::fixtures::{active, channel, ended, me};
use super::super::shown::Stage;
use super::super::{Control, Effect, Event, Setback};
use super::{effects, with_room};

#[test]
fn leave_after_the_sdk_answered_but_before_the_call_shows_leaves_that_attempt() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(
        Event::JoinPressed {
            account: me(),
            channel: channel(1),
        },
        t0,
    );
    state.step(
        Event::JoinAnswered {
            join: 1,
            result: Ok(CallAttemptId::from_raw(7)),
        },
        t0,
    );
    let leave = Event::LeavePressed {
        account: me(),
        channel: channel(1),
    };
    assert_eq!(
        effects(&mut state, leave, t0),
        [
            Effect::CancelJoin { join: 1 },
            Effect::Control {
                account: me(),
                attempt: CallAttemptId::from_raw(7),
                control: Control::Leave,
            },
        ]
    );
}

#[test]
fn leave_belongs_to_its_stage() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    // In a call on channel 1, joining channel 2.
    state.step(
        Event::ClientPosted(Some(active(
            me(),
            7,
            channel(1),
            CallPhase::Connected,
            LocalAudio::Live,
            &[2],
            &[],
        ))),
        t0,
    );
    let join = effects(
        &mut state,
        Event::JoinPressed {
            account: me(),
            channel: channel(2),
        },
        t0,
    );
    assert_eq!(join.len(), 1);
    // Leave on channel 2's (joining) stage gives up that Join only: the call on 1 stays.
    assert_eq!(
        effects(
            &mut state,
            Event::LeavePressed {
                account: me(),
                channel: channel(2),
            },
            t0,
        ),
        [Effect::CancelJoin { join: 1 }]
    );
    // Leave on a stage that is neither does nothing.
    assert_eq!(
        effects(
            &mut state,
            Event::LeavePressed {
                account: me(),
                channel: channel(2),
            },
            t0,
        ),
        Vec::<Effect>::new()
    );
}

#[test]
fn a_join_elsewhere_replaces_the_one_on_its_way() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(
        Event::JoinPressed {
            account: me(),
            channel: channel(1),
        },
        t0,
    );
    let effects = effects(
        &mut state,
        Event::JoinPressed {
            account: me(),
            channel: channel(2),
        },
        t0,
    );
    assert!(
        matches!(
            effects.as_slice(),
            [Effect::CancelJoin { join: 1 }, Effect::Join { join: 2, channel: to, .. }] if *to == channel(2)
        ),
        "{effects:?}"
    );
    assert!(matches!(
        state.stage(me(), channel(1)),
        Stage::Outside { .. }
    ));
    assert!(matches!(
        state.stage(me(), channel(2)),
        Stage::Joining { .. }
    ));
}

#[test]
fn a_failed_join_keeps_the_microphone_you_chose() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(Event::JoinMicPressed, t0);
    state.step(
        Event::JoinPressed {
            account: me(),
            channel: channel(1),
        },
        t0,
    );
    state.step(
        Event::JoinAnswered {
            join: 1,
            result: Err(CallError::Offline),
        },
        t0,
    );
    assert!(!state.join_mic(), "trying again arrives as chosen");
}

#[test]
fn an_ending_before_the_answer_and_a_switch_between_accounts_end_the_join() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(
        Event::JoinPressed {
            account: me(),
            channel: channel(1),
        },
        t0,
    );
    // A cross-account switch shows no call while the previous one drains: still joining.
    state.step(Event::ClientPosted(None), t0);
    assert!(matches!(
        state.stage(me(), channel(1)),
        Stage::Joining { .. }
    ));
    // The attempt ends before its answer arrives; the answer then finds it ended.
    state.step(
        Event::ClientPosted(Some(ended(me(), 7, channel(1), CallEndReason::JoinTimeout))),
        t0,
    );
    state.step(
        Event::JoinAnswered {
            join: 1,
            result: Ok(CallAttemptId::from_raw(7)),
        },
        t0,
    );
    assert!(matches!(
        state.stage(me(), channel(1)),
        Stage::Outside {
            setback: Some(Setback::Failed),
            ..
        }
    ));
}

#[test]
fn leave_while_joining_gives_the_join_up() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(
        Event::JoinPressed {
            account: me(),
            channel: channel(1),
        },
        t0,
    );
    assert_eq!(
        effects(
            &mut state,
            Event::LeavePressed {
                account: me(),
                channel: channel(1),
            },
            t0,
        ),
        [Effect::CancelJoin { join: 1 }]
    );
    assert!(matches!(
        state.stage(me(), channel(1)),
        Stage::Outside { join: Some(_), .. }
    ));
}
