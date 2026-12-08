//! Calls in the shell, headless (`docs/design.md` §17): a call channel's stage and its people
//! in the list, what the stage's presses send, and what navigating sends (nothing). No SDK
//! runs: the tests post the SDK's call views themselves and read the commands the shell sends.

use papo_sdk::{AccountId, CallAttemptId, CallPhase, LocalAudio, Uuid};
use papo_sdk_ui::VoiceCapability;
use rune::Runtime;
use tokio::sync::mpsc;

use super::composer::{channel_id, writing};
use super::navigation::{ana, click};
use super::{FRAME_S, Shell, tree};
use crate::call::Control;
use crate::call::control::Command;
use crate::call::fixtures::{account_view, active, member};
use crate::call_stage::{JOIN_KEY, LEAVE_KEY, MIC_KEY, SOUND_KEY, STAGE_KEY};
use crate::channel_pane::{channel_key, participant_key};

/// Lumen's account in the composer's fixture.
pub(super) fn lumen() -> AccountId {
    ana("Lumen").id
}

/// The call channel in the composer's fixture ("hangout").
pub(super) fn hangout() -> Uuid {
    Uuid::from_u128(3)
}

/// The app on Lumen's #general with the commands it sends readable, and `people` in hangout
/// (person numbers, `talking` among them).
pub(super) fn with_room(
    people: &[u128],
    talking: &[u128],
) -> (Runtime<Shell>, mpsc::UnboundedReceiver<Command>) {
    with_room_from(writing(""), people, talking)
}

/// [`with_room`], from `rt` showing #general.
pub(super) fn with_room_from(
    mut rt: Runtime<Shell>,
    people: &[u128],
    talking: &[u128],
) -> (Runtime<Shell>, mpsc::UnboundedReceiver<Command>) {
    let (commands, inbox) = mpsc::unbounded_channel();
    let members: Vec<_> = people
        .iter()
        .map(|&n| member(n, talking.contains(&n), n % 2 == 0))
        .collect();
    let view = account_view(
        &[(hangout(), members)],
        &[(hangout(), VoiceCapability::Allowed)],
    );
    // The app's poll: the call's places come from it, as in the window.
    rt.poll = Some(Shell::poll);
    rt.update(move |shell, tx| {
        shell.calls.commands = Some(commands);
        shell.call_account_posted(lumen(), Some(view), tx);
    });
    rt.frame(FRAME_S);
    (rt, inbox)
}

pub(super) fn sent(inbox: &mut mpsc::UnboundedReceiver<Command>) -> Vec<Command> {
    std::iter::from_fn(|| inbox.try_recv().ok()).collect()
}

pub(super) fn open_hangout(rt: &mut Runtime<Shell>) {
    click(rt, &channel_key(&channel_id(3)));
}

/// The client's call: attempt `attempt` on hangout with persons 2 and 3, in `phase`.
pub(super) fn post_call(
    rt: &mut Runtime<Shell>,
    attempt: u64,
    phase: CallPhase,
    audio: LocalAudio,
) {
    let call = active(lumen(), attempt, hangout(), phase, audio, &[2, 3], &[]);
    rt.update(move |shell, tx| {
        shell.client_call_posted(Some(call), tx);
    });
    rt.frame(FRAME_S);
}

#[test]
fn the_list_shows_who_is_in_a_call_channel_and_visiting_it_sends_nothing() {
    let (mut rt, mut inbox) = with_room(&[2, 3], &[3]);
    let channel = channel_id(3);
    for user in [2, 3] {
        assert!(
            rt.find(&participant_key(&channel, Uuid::from_u128(user)))
                .is_some(),
            "{}",
            tree(&rt)
        );
    }
    let tree_now = tree(&rt);
    assert!(tree_now.contains("hangout, 2 in the call"), "{tree_now}");
    assert!(tree_now.contains("p3, speaking"), "{tree_now}");
    assert!(tree_now.contains("p2, microphone off"), "{tree_now}");
    // No stage on a text channel.
    assert!(rt.find(STAGE_KEY).is_none());

    open_hangout(&mut rt);
    assert!(rt.find(STAGE_KEY).is_some(), "{}", tree(&rt));
    assert!(rt.find(JOIN_KEY).is_some());
    assert!(rt.find(LEAVE_KEY).is_none());
    // Away and back, to another server and back: still nothing sent.
    click(&mut rt, &channel_key(&channel_id(1)));
    open_hangout(&mut rt);
    assert!(sent(&mut inbox).is_empty(), "visiting is not joining");
}

#[test]
fn join_sends_one_join_with_the_microphone_on_and_the_camera_off() {
    let (mut rt, mut inbox) = with_room(&[2], &[]);
    open_hangout(&mut rt);
    click(&mut rt, JOIN_KEY);
    click(&mut rt, JOIN_KEY);
    let sent = sent(&mut inbox);
    let [
        Command::Join {
            account,
            channel,
            settings,
            ..
        },
    ] = sent.as_slice()
    else {
        panic!("one Join: {sent:?}");
    };
    assert_eq!((*account, *channel), (lumen(), hangout()));
    assert_eq!(settings.audio, LocalAudio::Live);
    assert!(!settings.camera_on);
    // While it joins: Connecting and Leave, no Join.
    assert!(rt.find(JOIN_KEY).is_none());
    assert!(tree(&rt).contains("Connecting…"));
}

#[test]
fn the_microphone_before_join_sets_how_you_arrive() {
    let (mut rt, mut inbox) = with_room(&[], &[]);
    open_hangout(&mut rt);
    assert!(tree(&rt).contains("Nobody's in the call"), "{}", tree(&rt));
    click(&mut rt, MIC_KEY);
    assert!(sent(&mut inbox).is_empty(), "choosing sends nothing");
    assert!(tree(&rt).contains("Join the call, microphone off"));
    click(&mut rt, JOIN_KEY);
    let sent = sent(&mut inbox);
    assert!(
        matches!(sent.as_slice(), [Command::Join { settings, .. }] if settings.audio == LocalAudio::MicOff),
        "{sent:?}"
    );
}

#[test]
fn in_the_call_its_controls_act_on_the_attempt_on_screen() {
    let (mut rt, mut inbox) = with_room(&[2, 3], &[]);
    open_hangout(&mut rt);
    post_call(&mut rt, 7, CallPhase::Joined, LocalAudio::Live);
    assert!(tree(&rt).contains("Connecting…"), "until it connects");
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    assert!(!tree(&rt).contains("Connecting…"));
    assert!(rt.find(JOIN_KEY).is_none());
    click(&mut rt, MIC_KEY);
    click(&mut rt, SOUND_KEY);
    // A newer attempt is what the next press acts on.
    post_call(&mut rt, 8, CallPhase::Connected, LocalAudio::Live);
    click(&mut rt, LEAVE_KEY);
    let controls: Vec<_> = sent(&mut inbox)
        .into_iter()
        .map(|command| match command {
            Command::Control {
                account,
                attempt,
                control,
            } => {
                assert_eq!(account, lumen());
                (attempt, control)
            }
            other => panic!("{other:?}"),
        })
        .collect();
    let attempt = CallAttemptId::from_raw;
    assert_eq!(
        controls,
        [
            (attempt(7), Control::Mute(true)),
            (attempt(7), Control::SoundOff(true)),
            (attempt(8), Control::Leave),
        ]
    );
}

#[test]
fn sound_off_shows_both_off_and_the_rail_carries_the_call() {
    let (mut rt, _inbox) = with_room(&[2, 3], &[]);
    open_hangout(&mut rt);
    post_call(
        &mut rt,
        7,
        CallPhase::Connected,
        LocalAudio::SoundOff { mic_was_off: false },
    );
    let tree = tree(&rt);
    assert!(tree.contains("Turn on microphone"), "{tree}");
    assert!(tree.contains("Turn on sound"), "{tree}");
    assert!(tree.contains("You, sound off"), "{tree}");
    assert!(rt.find("rail-call").is_some(), "the disc on Lumen's tile");
    assert!(tree.contains("Lumen, in a call"), "{tree}");
}

#[test]
fn more_than_five_people_end_in_more() {
    let (rt, _inbox) = with_room(&[2, 3, 4, 5, 6, 7, 8], &[]);
    let tree = tree(&rt);
    assert!(tree.contains("2 more"), "{tree}");
    assert!(
        rt.find(&participant_key(&channel_id(3), Uuid::from_u128(7)))
            .is_none(),
        "the sixth is folded"
    );
}

#[test]
fn an_idle_call_asks_for_no_frame() {
    let (mut rt, _inbox) = with_room(&[2, 3], &[]);
    rt.poll = Some(Shell::poll);
    open_hangout(&mut rt);
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    // The stage's and the list's transitions settle.
    for _ in 0..90 {
        rt.frame(FRAME_S);
    }
    assert!(!rt.frame(FRAME_S), "no frame asked for");
    assert!(rt.state.calls.wake_s.is_none(), "no ring to wait out");
}

#[test]
fn a_ring_s_hold_asks_to_wake_when_it_ends() {
    let (mut rt, _inbox) = with_room(&[2, 3], &[3]);
    rt.poll = Some(Shell::poll);
    // Person 3 stops talking: the ring holds, and the shell asks to wake when it ends.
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
    assert!(rt.state.calls.wake_s.is_some(), "the hold's end is awaited");
}

#[test]
fn a_crowded_room_folds_its_last_avatars_and_never_pushes_join_off_the_stage() {
    let (mut rt, _inbox) = with_room(&[2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], &[]);
    open_hangout(&mut rt);
    // The parts are measured at the first layout, the count follows at the next.
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    let rect = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .expect("the element is drawn")
            .rect
    };
    let stage = rect(STAGE_KEY);
    let join = rect(JOIN_KEY);
    assert!(
        join[0] + join[2] <= stage[0] + stage[2],
        "Join inside the stage: {join:?} in {stage:?}"
    );
    let tree = tree(&rt);
    let folded = (1..=11).any(|n| tree.contains(&format!("\"{n} more, opens the people list\"")));
    assert!(folded, "{tree}");
}
