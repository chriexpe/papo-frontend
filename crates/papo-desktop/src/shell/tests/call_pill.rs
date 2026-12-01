//! The call pill and its card in the shell, headless (`docs/design.md` §17.3, §17.6): where the
//! pill shows, what its controls send (fenced to the call they showed), the card and the way
//! back, a person's volume, an ending's pill, and that a round trip nobody sees redraws
//! nothing. No SDK runs: the tests post the call views and read the commands sent.

use std::cell::Cell;
use std::rc::Rc;

use papo_sdk::{
    AudioTarget, CallAttemptId, CallEndReason, CallPhase, LocalAudio, PlaybackSettings,
};
use papo_sdk_ui::ClientCall;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::calls::{hangout, lumen, open_hangout, post_call, sent, with_room};
use super::composer::channel_id;
use super::navigation::click;
use super::{FRAME_S, Shell, tree};
use crate::call::Control;
use crate::call::control::Command;
use crate::call::fixtures::{active, ended, user};
use crate::call_card::person_menu::VOLUME_KEY;
use crate::call_card::{CALL_CARD_KEY, CARD_GO_KEY, card_person_key};
use crate::call_pill::{CALL_PILL_KEY, PILL_RETRY_KEY};
use crate::call_stage::STAGE_KEY;
use crate::channel_pane::channel_key;

/// The call's attempt 7 on hangout, connected, seen from #general.
fn in_call_elsewhere() -> (
    Runtime<Shell>,
    tokio::sync::mpsc::UnboundedReceiver<Command>,
) {
    let (mut rt, inbox) = with_room(&[2, 3], &[]);
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    (rt, inbox)
}

/// Posts the client's call, returning whether the window redraws for it.
fn posted(rt: &mut Runtime<Shell>, call: ClientCall) -> bool {
    let changed = Rc::new(Cell::new(false));
    let seen = Rc::clone(&changed);
    rt.update(move |shell, tx| seen.set(shell.client_call_posted(Some(call), tx)));
    rt.frame(FRAME_S);
    changed.get()
}

fn with_round_trip(round_trip_ms: u32) -> ClientCall {
    let mut call = active(
        lumen(),
        7,
        hangout(),
        CallPhase::Connected,
        LocalAudio::Live,
        &[2, 3],
        &[],
    );
    if let ClientCall::Active(view) = &mut call {
        view.round_trip_ms = Some(round_trip_ms);
    }
    call
}

#[test]
fn the_pill_shows_in_other_conversations_and_the_stage_is_the_call_in_its_own() {
    let (mut rt, _inbox) = in_call_elsewhere();
    assert!(rt.find(CALL_PILL_KEY).is_some(), "on #general");
    assert!(
        tree(&rt).contains("Call in hangout on Lumen"),
        "{}",
        tree(&rt)
    );
    open_hangout(&mut rt);
    assert!(rt.find(CALL_PILL_KEY).is_none(), "in hangout: no pill");
    assert!(rt.find(STAGE_KEY).is_some());
}

#[test]
fn the_pill_s_controls_act_on_the_call_it_shows() {
    let (mut rt, mut inbox) = in_call_elsewhere();
    click(&mut rt, "call-pill-mic");
    click(&mut rt, "call-pill-leave");
    let controls: Vec<_> = sent(&mut inbox)
        .into_iter()
        .map(|command| match command {
            Command::Control {
                account,
                attempt,
                control,
            } => (account, attempt, control),
            other => panic!("{other:?}"),
        })
        .collect();
    let attempt = CallAttemptId::from_raw(7);
    assert_eq!(
        controls,
        [
            (lumen(), attempt, Control::Mute(true)),
            (lumen(), attempt, Control::Leave),
        ]
    );
}

#[test]
fn the_card_opens_from_the_pill_and_goes_back_to_the_call() {
    let (mut rt, _inbox) = in_call_elsewhere();
    click(&mut rt, "call-pill-body");
    assert!(rt.find(CALL_CARD_KEY).is_some());
    let tree = tree(&rt);
    assert!(tree.contains("Turn off sound"), "{tree}");
    assert!(tree.contains("Go to hangout"), "{tree}");
    click(&mut rt, CARD_GO_KEY);
    assert!(rt.find(CALL_CARD_KEY).is_none());
    assert!(rt.find(STAGE_KEY).is_some(), "the call's channel shows");
    assert_eq!(
        rt.state.nav.selected_channel(),
        Some(channel_id(3).as_str())
    );
}

#[test]
fn a_round_trip_nobody_sees_redraws_nothing() {
    let (mut rt, _inbox) = in_call_elsewhere();
    assert!(!posted(&mut rt, with_round_trip(30)), "the card is folded");
    assert!(!posted(&mut rt, with_round_trip(31)), "still folded");
    click(&mut rt, "call-pill-body");
    assert!(posted(&mut rt, with_round_trip(45)), "the card says it");
    assert!(tree(&rt).contains("45 ms"), "{}", tree(&rt));
}

#[test]
fn a_call_on_the_pill_asks_for_no_frame_while_nothing_changes() {
    let (mut rt, _inbox) = in_call_elsewhere();
    rt.poll = Some(Shell::poll);
    for _ in 0..90 {
        rt.frame(FRAME_S);
    }
    assert!(!rt.frame(FRAME_S), "no frame asked for");
    assert!(
        rt.state.calls.wake_s.is_none(),
        "nobody talked: nothing to wait out"
    );
}

#[test]
fn a_person_s_volume_is_heard_from_their_menu_on_the_card() {
    let (mut rt, mut inbox) = in_call_elsewhere();
    click(&mut rt, "call-pill-body");
    click(&mut rt, &card_person_key(user(2)));
    assert!(rt.find(VOLUME_KEY).is_some(), "their menu, with the volume");
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    rt.frame(FRAME_S);
    let commands = sent(&mut inbox);
    assert!(
        commands.iter().any(|command| matches!(
            command,
            Command::Control {
                control: Control::Playback { target, playback },
                ..
            } if *target == AudioTarget::microphone(user(2))
                && *playback == PlaybackSettings::new(105, false)
        )),
        "{commands:?}"
    );
    assert_eq!(
        rt.state.call.volume(user(2)),
        PlaybackSettings::new(105, false)
    );
}

#[test]
fn you_left_offers_rejoin_until_you_move_on() {
    let (mut rt, mut inbox) = in_call_elsewhere();
    posted(
        &mut rt,
        ended(lumen(), 7, hangout(), CallEndReason::LocalLeave),
    );
    assert!(tree(&rt).contains("You left hangout"), "{}", tree(&rt));
    click(&mut rt, PILL_RETRY_KEY);
    assert!(matches!(
        sent(&mut inbox).as_slice(),
        [Command::Join { channel, .. }] if *channel == hangout()
    ));

    let (mut rt, _inbox) = in_call_elsewhere();
    posted(
        &mut rt,
        ended(lumen(), 7, hangout(), CallEndReason::LocalLeave),
    );
    click(&mut rt, &channel_key(&channel_id(2)));
    assert!(rt.find(CALL_PILL_KEY).is_none(), "moved on");
}
