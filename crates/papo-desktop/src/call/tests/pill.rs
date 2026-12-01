//! The call pill from the call state: where it shows, who it shows talking and for how long
//! (held under the pointer), and its problem.

use std::time::{Duration, Instant};

use papo_sdk::{AccountId, CallPhase, ConnectionQuality, LocalAudio, MediaTransportState, Uuid};
use papo_sdk_ui::{ClientCall, RECENT_TALKER_WINDOW};

use super::super::fixtures::{active, channel, me, user};
use super::super::pill::{Pill, PillCall, Problem};
use super::super::{CallState, Event};
use super::with_room;

/// Another account, on another server, with no call.
fn elsewhere() -> AccountId {
    AccountId::new(
        papo_sdk::ServerAddress::parse("https://other.example.invalid")
            .unwrap()
            .id(),
        user(1),
    )
}

fn in_call(state: &mut CallState, talking: &[u128], at: Instant) {
    let call = active(
        me(),
        7,
        channel(1),
        CallPhase::Connected,
        LocalAudio::Live,
        &[2, 3, 4, 5],
        talking,
    );
    state.step(Event::ClientPosted(Some(call)), at);
}

fn call_pill(state: &CallState, on_stage: Option<(AccountId, Uuid)>) -> PillCall {
    match state.pill(on_stage) {
        Some(Pill::Call(shown)) => shown,
        other => panic!("expected a call's pill, got {other:?}"),
    }
}

fn talker_users(call: &PillCall) -> Vec<Uuid> {
    call.talkers.iter().map(|person| person.user).collect()
}

#[test]
fn the_pill_shows_everywhere_but_the_call_s_own_stage_whichever_server_shows() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    in_call(&mut state, &[], t0);
    assert_eq!(
        state.pill(Some((me(), channel(1)))),
        None,
        "the stage is the call"
    );
    let from_another_channel = call_pill(&state, Some((me(), channel(2))));
    let from_another_server = call_pill(&state, Some((elsewhere(), channel(1))));
    assert_eq!(from_another_channel, from_another_server);
    assert_eq!(
        (from_another_channel.account, from_another_channel.channel),
        (me(), channel(1)),
        "the pill's controls carry the call's own account and channel"
    );
}

#[test]
fn talkers_are_others_talking_first_then_who_spoke_in_the_last_8_s_three_at_most() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    in_call(&mut state, &[1, 2, 3, 4, 5], t0);
    let call = call_pill(&state, None);
    assert_eq!(call.talkers.len(), 3, "three at most");
    assert!(!talker_users(&call).contains(&user(1)), "never you");
    assert!(call.talkers.iter().all(|person| person.talking));
    // 2 and 3 stop; 4 keeps talking: 4 first and ringed, then the two who stopped.
    in_call(&mut state, &[4], t0 + Duration::from_secs(1));
    let at = t0 + Duration::from_secs(2);
    state.step(Event::Tick, at);
    let call = call_pill(&state, None);
    assert_eq!(talker_users(&call)[0], user(4));
    assert!(call.talkers[0].talking && !call.talkers[1].talking);
    // Past the window only the one still talking stays, and the pill waits for that moment.
    let expiry = state
        .next_change(None, true)
        .expect("a recent talker to wait out");
    assert_eq!(
        expiry,
        t0 + Duration::from_secs(1) + RECENT_TALKER_WINDOW,
        "when they stopped, plus 8 s"
    );
    state.step(Event::Tick, expiry);
    assert_eq!(talker_users(&call_pill(&state, None)), [user(4)]);
}

#[test]
fn without_the_pill_showing_talkers_only_rings_wake_the_window() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    in_call(&mut state, &[2], t0);
    in_call(&mut state, &[], t0 + Duration::from_secs(1));
    let ring = state.next_change(None, false).expect("the ring's hold");
    assert!(ring < t0 + Duration::from_secs(2));
    state.step(Event::Tick, ring);
    assert_eq!(
        state.next_change(None, false),
        None,
        "recency nobody sees: no wake"
    );
    assert!(
        state.next_change(None, true).is_some(),
        "the pill's recency: one wake"
    );
}

#[test]
fn who_talks_holds_while_held_and_follows_again_once_let_go() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    in_call(&mut state, &[2], t0);
    state.step(Event::TalkersHeld(true), t0);
    in_call(&mut state, &[2, 3, 4], t0 + Duration::from_millis(100));
    let held = call_pill(&state, None);
    assert_eq!(
        talker_users(&held),
        [user(2)],
        "nobody joins the pill under the pointer"
    );
    assert!(held.talkers[0].talking, "rings stay live");
    state.step(Event::TalkersHeld(false), t0 + Duration::from_millis(200));
    assert_eq!(call_pill(&state, None).talkers.len(), 3);
}

#[test]
fn a_problem_replaces_the_talkers_and_the_name() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    let mut call = active(
        me(),
        7,
        channel(1),
        CallPhase::Joined,
        LocalAudio::Live,
        &[2],
        &[],
    );
    state.step(Event::ClientPosted(Some(call.clone())), t0);
    assert_eq!(call_pill(&state, None).problem, Some(Problem::Connecting));
    if let ClientCall::Active(view) = &mut call {
        view.phase = CallPhase::Connected;
        view.transport = MediaTransportState::Disconnected;
    }
    state.step(Event::ClientPosted(Some(call.clone())), t0);
    assert_eq!(call_pill(&state, None).problem, Some(Problem::Reconnecting));
    // Reconnecting says more than a weak connection.
    if let ClientCall::Active(view) = &mut call {
        view.connection_quality = Some(ConnectionQuality::Weak);
    }
    state.step(Event::ClientPosted(Some(call.clone())), t0);
    assert_eq!(call_pill(&state, None).problem, Some(Problem::Reconnecting));
    if let ClientCall::Active(view) = &mut call {
        view.transport = MediaTransportState::Connected;
    }
    state.step(Event::ClientPosted(Some(call.clone())), t0);
    assert_eq!(call_pill(&state, None).problem, Some(Problem::Weak));
    assert!(!Problem::Weak.ringed(), "nothing is under way: no ring");
    if let ClientCall::Active(view) = &mut call {
        view.connection_quality = Some(ConnectionQuality::Good);
    }
    state.step(Event::ClientPosted(Some(call)), t0);
    assert_eq!(call_pill(&state, None).problem, None);
}
