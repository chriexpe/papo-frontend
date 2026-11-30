//! The call's presentation state: what each event asks the shell to do, and what a stage then
//! shows. No SDK runs; the views are posted by hand and the clock is chosen.

use std::time::Instant;

use papo_sdk::{CallAttemptId, CallEndReason, CallError, CallPhase, LocalAudio};
use papo_sdk_ui::VoiceCapability;

use super::fixtures::{account_view, active, channel, ended, me, member};
use super::shown::{JoinControls, Person, PersonAudio, Stage};
use super::{CallState, Control, Effect, Event, Setback};

/// A state that sees `channel(1)` with persons 2 and 3 in it, and may join it.
pub(super) fn with_room(t0: Instant) -> CallState {
    let mut state = CallState::new(true, t0);
    let view = account_view(
        &[(
            channel(1),
            vec![member(2, false, false), member(3, false, true)],
        )],
        &[
            (channel(1), VoiceCapability::Allowed),
            (channel(2), VoiceCapability::Allowed),
        ],
    );
    let effects = state.step(Event::AccountPosted(me(), Some(view)), t0);
    assert!(effects.is_empty(), "seeing a room does nothing");
    state
}

pub(super) fn effects(state: &mut CallState, event: Event, at: Instant) -> Vec<Effect> {
    state.step(event, at).into_iter().collect()
}

fn join_of(effects: &[Effect]) -> (u64, LocalAudio, bool) {
    match effects {
        [
            Effect::Join {
                join,
                account,
                channel: joined,
                settings,
            },
        ] => {
            assert_eq!((*account, *joined), (me(), channel(1)));
            (*join, settings.audio, settings.camera_on)
        }
        other => panic!("expected one Join, got {other:?}"),
    }
}

#[test]
fn a_room_seen_from_outside_offers_join_and_nothing_else() {
    let t0 = Instant::now();
    let state = with_room(t0);
    let Stage::Outside {
        people,
        join,
        setback,
    } = state.stage(me(), channel(1))
    else {
        panic!("not outside");
    };
    assert_eq!(join, Some(JoinControls { mic_on: true }));
    assert_eq!(setback, None);
    let names: Vec<_> = people.iter().map(|person| person.name.as_deref()).collect();
    assert_eq!(names, [Some("p2"), Some("p3")]);
    assert_eq!(people[1].audio, PersonAudio::MicOff);
    assert_eq!(people[0].audio, PersonAudio::Heard);
    // An empty channel: nobody, Join still there.
    let Stage::Outside { people, join, .. } = state.stage(me(), channel(2)) else {
        panic!("not outside");
    };
    assert_eq!(people, Vec::<Person>::new());
    assert!(join.is_some());
}

#[test]
fn join_arrives_as_chosen_with_the_camera_off_and_the_choice_resets() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    let (_, audio, camera) = join_of(&effects(
        &mut state,
        Event::JoinPressed {
            account: me(),
            channel: channel(1),
        },
        t0,
    ));
    assert_eq!(audio, LocalAudio::Live, "the desktop joins with the mic on");
    assert!(!camera);
    state.step(
        Event::JoinAnswered {
            join: 1,
            result: Err(CallError::Offline),
        },
        t0,
    );

    state.step(Event::JoinMicPressed, t0);
    assert!(!state.join_mic());
    let (_, audio, _) = join_of(&effects(
        &mut state,
        Event::JoinPressed {
            account: me(),
            channel: channel(1),
        },
        t0,
    ));
    assert_eq!(audio, LocalAudio::MicOff);
    // Joined as chosen: the next Join starts from the default again.
    state.step(
        Event::ClientPosted(Some(active(
            me(),
            7,
            channel(1),
            CallPhase::Preparing,
            LocalAudio::MicOff,
            &[2],
            &[],
        ))),
        t0,
    );
    assert!(state.join_mic(), "the next Join is back to the default");
}

#[test]
fn one_join_at_a_time_and_none_into_the_call_you_are_in() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    let press = || Event::JoinPressed {
        account: me(),
        channel: channel(1),
    };
    assert_eq!(effects(&mut state, press(), t0).len(), 1);
    assert!(effects(&mut state, press(), t0).is_empty(), "double press");
    state.step(
        Event::ClientPosted(Some(active(
            me(),
            7,
            channel(1),
            CallPhase::Connected,
            LocalAudio::Live,
            &[2, 3],
            &[],
        ))),
        t0,
    );
    assert!(effects(&mut state, press(), t0).is_empty(), "already in it");
}

#[test]
fn a_join_shows_connecting_until_the_call_connects() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(
        Event::JoinPressed {
            account: me(),
            channel: channel(1),
        },
        t0,
    );
    assert!(matches!(
        state.stage(me(), channel(1)),
        Stage::Joining { .. }
    ));
    // The answer comes before the client's call shows the attempt: still joining.
    state.step(
        Event::JoinAnswered {
            join: 1,
            result: Ok(CallAttemptId::from_raw(7)),
        },
        t0,
    );
    assert!(matches!(
        state.stage(me(), channel(1)),
        Stage::Joining { .. }
    ));
    let preparing = active(
        me(),
        7,
        channel(1),
        CallPhase::Preparing,
        LocalAudio::Live,
        &[2, 3],
        &[],
    );
    state.step(Event::ClientPosted(Some(preparing)), t0);
    let Stage::Inside {
        people, connecting, ..
    } = state.stage(me(), channel(1))
    else {
        panic!("not inside");
    };
    assert!(connecting);
    assert!(
        people.last().is_some_and(|person| person.you),
        "you go last"
    );
    let connected = active(
        me(),
        7,
        channel(1),
        CallPhase::Connected,
        LocalAudio::Live,
        &[2, 3],
        &[],
    );
    state.step(Event::ClientPosted(Some(connected)), t0);
    assert!(matches!(
        state.stage(me(), channel(1)),
        Stage::Inside {
            connecting: false,
            ..
        }
    ));
}

#[test]
fn a_refused_join_says_why_on_its_stage_until_the_next_join() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    for (error, said) in [
        (CallError::Forbidden, Some(Setback::CantJoin)),
        (CallError::Offline, Some(Setback::Failed)),
        (CallError::ReleasePending, Some(Setback::Failed)),
        (CallError::Closed, None),
    ] {
        let effects = effects(
            &mut state,
            Event::JoinPressed {
                account: me(),
                channel: channel(1),
            },
            t0,
        );
        let (join, _, _) = join_of(&effects);
        state.step(
            Event::JoinAnswered {
                join,
                result: Err(error),
            },
            t0,
        );
        let Stage::Outside { setback, join, .. } = state.stage(me(), channel(1)) else {
            panic!("not outside");
        };
        assert_eq!(setback, said, "{error:?}");
        assert!(join.is_some(), "Join stays: it is how you try again");
        // Only its own channel says it.
        assert!(matches!(
            state.stage(me(), channel(2)),
            Stage::Outside { setback: None, .. }
        ));
    }
}

#[test]
fn a_late_answer_to_an_earlier_join_is_let_go() {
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
        Event::LeavePressed {
            account: me(),
            channel: channel(1),
        },
        t0,
    );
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
    assert!(matches!(
        state.stage(me(), channel(1)),
        Stage::Joining { .. }
    ));
}

#[test]
fn controls_act_on_the_attempt_on_screen_with_the_sound_off_rule_left_to_the_sdk() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    let call = |audio| {
        Event::ClientPosted(Some(active(
            me(),
            7,
            channel(1),
            CallPhase::Connected,
            audio,
            &[2],
            &[],
        )))
    };
    let control = |control| Effect::Control {
        account: me(),
        attempt: CallAttemptId::from_raw(7),
        control,
    };
    state.step(call(LocalAudio::Live), t0);
    assert_eq!(
        effects(&mut state, Event::MicPressed, t0),
        [control(Control::Mute(true))]
    );
    assert_eq!(
        effects(&mut state, Event::SoundPressed, t0),
        [control(Control::SoundOff(true))]
    );
    // Sound off: the mic shows off, and pressing it asks for it on (the SDK brings sound back).
    state.step(call(LocalAudio::SoundOff { mic_was_off: false }), t0);
    let Stage::Inside { people, audio, .. } = state.stage(me(), channel(1)) else {
        panic!("not inside");
    };
    assert!(audio.mic_muted() && audio.sound_off());
    let you = people.iter().find(|person| person.you).unwrap();
    assert_eq!(you.audio, PersonAudio::SoundOff);
    assert_eq!(
        effects(&mut state, Event::MicPressed, t0),
        [control(Control::Mute(false))]
    );
    assert_eq!(
        effects(&mut state, Event::SoundPressed, t0),
        [control(Control::SoundOff(false))]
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
        [control(Control::Leave)]
    );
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

#[test]
fn each_new_call_quiets_media_once() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    let call = |attempt| {
        Event::ClientPosted(Some(active(
            me(),
            attempt,
            channel(1),
            CallPhase::Connected,
            LocalAudio::Live,
            &[2],
            &[],
        )))
    };
    assert_eq!(effects(&mut state, call(7), t0), [Effect::QuietMedia]);
    // Every later view of the same call: media played during it keeps playing.
    assert_eq!(effects(&mut state, call(7), t0), Vec::<Effect>::new());
    state.step(
        Event::ClientPosted(Some(ended(me(), 7, channel(1), CallEndReason::LocalLeave))),
        t0,
    );
    assert_eq!(effects(&mut state, call(8), t0), [Effect::QuietMedia]);
}

mod joins;
mod shown;
