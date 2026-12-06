//! The call pill and its card in the shell, headless (`docs/design.md` §17.3, §17.6): where the
//! pill shows, what its controls send (fenced to the call they showed), the card and the way
//! back, a person's volume, an ending's pill, and that a round trip nobody sees redraws
//! nothing. No SDK runs: the tests post the call views and read the commands sent.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use papo_sdk::{
    AudioTarget, CallAttemptId, CallEndReason, CallPhase, LocalAudio, PlaybackSettings,
};
use papo_sdk_ui::{ClientCall, VoiceCapability};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::calls::{hangout, lumen, open_hangout, post_call, sent, with_room};
use super::composer::channel_id;
use super::navigation::{click, entry, named};
use super::{FRAME_S, Shell, tree};
use crate::call::Control;
use crate::call::control::Command;
use crate::call::fixtures::{account_view, active, ended, member, user};
use crate::call_card::person_menu::VOLUME_KEY;
use crate::call_card::{CALL_CARD_KEY, CARD_GO_KEY, card_person_key};
use crate::call_pill::account::ACCOUNT_CALL_KEY;
use crate::call_pill::{CALL_PILL_KEY, PILL_RETRY_KEY};
use crate::call_stage::STAGE_KEY;
use crate::channel_pane::channel_key;
use crate::rail::tile_key;
use crate::voice_settings::{CallControls, VoiceSettings};

/// The call's attempt 7 on hangout, connected, seen from #general.
pub(super) fn in_call_elsewhere() -> (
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

/// Voice and video's Call controls set to `controls`.
pub(super) fn place_pill(rt: &mut Runtime<Shell>, controls: CallControls) {
    rt.update(move |shell, tx| {
        let settings = VoiceSettings {
            controls,
            ..shell.voice_settings().clone()
        };
        shell.set_voice(settings, None, tx);
    });
    rt.frame(FRAME_S);
}

#[test]
fn a_round_trip_redraws_only_where_it_is_drawn() {
    let (mut rt, _inbox) = in_call_elsewhere();
    assert!(
        !posted(&mut rt, with_round_trip(30)),
        "the floating pill doesn't say it, and its card is folded"
    );
    click(&mut rt, "call-pill-body");
    assert!(
        posted(&mut rt, with_round_trip(31)),
        "the open card says it"
    );
    click(&mut rt, "call-pill-body");
    place_pill(&mut rt, CallControls::AboveAccount);
    assert!(
        posted(&mut rt, with_round_trip(32)),
        "the pill above the account says it"
    );
    let mut again = with_round_trip(32);
    if let ClientCall::Active(view) = &mut again {
        view.version += 1;
    }
    assert!(!posted(&mut rt, again), "a new version saying the same");
    // In the call's own channel no pill shows: the round trip is drawn nowhere.
    open_hangout(&mut rt);
    assert!(!posted(&mut rt, with_round_trip(33)));
}

#[test]
fn call_controls_places_one_pill_and_each_opens_the_card_from_where_it_is() {
    let (mut rt, _inbox) = in_call_elsewhere();
    assert!(rt.find(CALL_PILL_KEY).is_some(), "floating by default");
    assert!(rt.find(ACCOUNT_CALL_KEY).is_none());
    place_pill(&mut rt, CallControls::AboveAccount);
    assert!(rt.find(CALL_PILL_KEY).is_none());
    assert!(rt.find(ACCOUNT_CALL_KEY).is_some(), "above the account now");
    click(&mut rt, "call-account-body");
    assert!(
        rt.find(CALL_CARD_KEY).is_some(),
        "grown up from the account pill"
    );
    // The card covers the pill; its own copy of the pill's rows folds it.
    click(&mut rt, "call-card-body");
    assert!(rt.find(CALL_CARD_KEY).is_none(), "folded again");
}

#[test]
fn the_card_never_outlives_its_call() {
    let (mut rt, _inbox) = in_call_elsewhere();
    click(&mut rt, "call-pill-body");
    assert!(rt.find(CALL_CARD_KEY).is_some());
    posted(
        &mut rt,
        ended(lumen(), 7, hangout(), CallEndReason::ConnectionLost),
    );
    assert!(rt.find(CALL_CARD_KEY).is_none());
    post_call(&mut rt, 8, CallPhase::Connected, LocalAudio::Live);
    assert!(
        rt.find(CALL_CARD_KEY).is_none(),
        "the next call doesn't reopen it"
    );
    assert!(rt.state.calls.card.is_none());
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
        rt.state.call.volume(AudioTarget::microphone(user(2))),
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

#[test]
fn a_ring_s_hold_ending_in_a_watched_room_redraws_the_list() {
    let (mut rt, _inbox) = with_room(&[2, 3], &[3]);
    assert!(tree(&rt).contains("p3, speaking"), "{}", tree(&rt));
    let quiet = account_view(
        &[(
            hangout(),
            vec![member(2, false, false), member(3, false, false)],
        )],
        &[(hangout(), VoiceCapability::Allowed)],
    );
    rt.update(move |shell, tx| {
        shell.call_account_posted(lumen(), Some(quiet), tx);
    });
    rt.frame(FRAME_S);
    assert!(tree(&rt).contains("p3, speaking"), "the ring holds");
    rt.state.instants = || Instant::now() + Duration::from_secs(1);
    let changed = Rc::new(Cell::new(false));
    let seen = Rc::clone(&changed);
    rt.update(move |shell, tx| seen.set(shell.poll_call(f64::MAX, tx)));
    rt.frame(FRAME_S);
    assert!(changed.get(), "the hold's end is drawn");
    assert!(!tree(&rt).contains("p3, speaking"), "{}", tree(&rt));
}

#[test]
fn escape_closes_a_person_s_menu_then_folds_the_card() {
    let (mut rt, _inbox) = in_call_elsewhere();
    click(&mut rt, "call-pill-body");
    click(&mut rt, &card_person_key(user(2)));
    assert!(rt.find(VOLUME_KEY).is_some());
    let escape = KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    };
    rt.key(escape.clone());
    rt.frame(FRAME_S);
    assert!(rt.find(VOLUME_KEY).is_none(), "the menu first");
    assert!(rt.find(CALL_CARD_KEY).is_some(), "the card stays");
    rt.key(escape);
    rt.frame(FRAME_S);
    assert!(rt.find(CALL_CARD_KEY).is_none(), "then the card");
}

#[test]
fn moving_on_from_the_stage_waits_out_a_talker_the_pill_now_shows() {
    let (mut rt, _inbox) = with_room(&[2, 3], &[]);
    open_hangout(&mut rt);
    let talking = active(
        lumen(),
        7,
        hangout(),
        CallPhase::Connected,
        LocalAudio::Live,
        &[2, 3],
        &[2],
    );
    posted(&mut rt, talking);
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    // The ring's hold runs out on the stage: nothing more to wait for there.
    rt.state.instants = || Instant::now() + Duration::from_secs(1);
    rt.update(|shell, tx| {
        shell.poll_call(f64::MAX, tx);
    });
    assert!(rt.state.calls.wake_s.is_none());
    click(&mut rt, &channel_key(&channel_id(1)));
    assert!(rt.find(CALL_PILL_KEY).is_some());
    assert!(
        rt.state.calls.wake_s.is_some(),
        "the pill shows who spoke: their 8 s are awaited"
    );
}

#[test]
fn on_another_server_the_pill_acts_on_the_call_s_own_account() {
    let (mut rt, mut inbox) = in_call_elsewhere();
    rt.update(|shell, tx| {
        let mut list = shell.nav.servers().clone();
        list.servers.push(entry("Mirante", &["lobby"]));
        shell.servers_changed(list, tx);
    });
    rt.frame(FRAME_S);
    click(&mut rt, &tile_key(named("Mirante")));
    assert_eq!(
        rt.state.nav.selected().map(|server| server.id),
        Some(named("Mirante"))
    );
    assert!(rt.find(CALL_PILL_KEY).is_some(), "the call follows you");
    click(&mut rt, "call-pill-leave");
    assert!(matches!(
        sent(&mut inbox).as_slice(),
        [Command::Control { account, attempt, control: Control::Leave }]
            if *account == lumen() && *attempt == CallAttemptId::from_raw(7)
    ));
}
