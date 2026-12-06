//! A call's places over time: who is placed first and where, that places hold still, the one
//! swap at a time to someone who starts talking, and growing or shrinking without a reshuffle.

use super::{
    CallSlots, Contender, Placed, SLOT_SWAP_HOLD, SlotKind, VOICE_SLOT_HOLD, VoiceHold, voice_hold,
};
use crate::calls::{RoomParticipantItem, Talkers, VoiceRoomView};
use papo_sdk::{SpeakingState, Uuid, VoiceDeviceState};
use std::time::{Duration, Instant};

fn user(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// Room 100 with `people` there (in the order given) and `talking` among them.
fn room(people: &[u128], talking: &[u128]) -> VoiceRoomView {
    VoiceRoomView {
        channel: user(100),
        participants: people
            .iter()
            .map(|&n| RoomParticipantItem {
                user: user(n),
                username: None,
                nickname: None,
                avatar_format: None,
                device: Some(VoiceDeviceState {
                    muted: false,
                    camera_on: false,
                    screen_sharing: false,
                    screen_audio: false,
                }),
                speaking: if talking.contains(&n) {
                    SpeakingState::Selected
                } else {
                    SpeakingState::NotSelected
                },
            })
            .collect(),
    }
}

/// Persons `ns`, each contending with `kind`, keyed by their number.
fn contenders(ns: &[u128], kind: SlotKind) -> Vec<Contender<u128>> {
    ns.iter()
        .map(|&n| Contender {
            key: n,
            user: user(n),
            kind,
            yours: false,
        })
        .collect()
}

fn keys(placed: &Placed<u128>) -> &[u128] {
    &placed.keys
}

#[test]
fn the_first_placement_takes_the_best_ranked_in_the_order_they_arrived() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe_room(&room(&[2, 3, 4, 5, 6], &[]), t0);
    talkers.observe_room(&room(&[2, 3, 4, 5, 6], &[6]), t0);
    let mut people = contenders(&[2, 3, 4], SlotKind::Anyone);
    people.extend(contenders(&[5], SlotKind::Camera));
    people.extend(contenders(&[6], SlotKind::Anyone));
    let mut slots = CallSlots::new();
    let placed = slots.place(&people, 3, &talkers, t0);
    // The camera, then the talker, then the earliest to arrive; laid out as they arrived.
    assert_eq!(keys(&placed), [2, 5, 6]);
    assert_eq!(placed.next_change, None);
}

#[test]
fn shares_come_first_then_talking_cameras_then_yours() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe_room(&room(&[1, 2, 3, 4], &[4]), t0);
    let mut people = vec![Contender {
        key: 1,
        user: user(1),
        kind: SlotKind::Camera,
        yours: true,
    }];
    people.extend(contenders(&[2, 4], SlotKind::Camera));
    people.extend(contenders(&[3], SlotKind::Share));
    let mut slots = CallSlots::new();
    assert_eq!(keys(&slots.place(&people, 1, &talkers, t0)), [3]);
    let mut slots = CallSlots::new();
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t0)), [3, 4]);
    let mut slots = CallSlots::new();
    assert_eq!(keys(&slots.place(&people, 3, &talkers, t0)), [1, 3, 4]);
}

#[test]
fn someone_waiting_who_starts_talking_takes_the_place_of_who_spoke_longest_ago_in_place() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    let everyone = [2, 3, 4, 5];
    talkers.observe_room(&room(&everyone, &[]), t0);
    let people = contenders(&everyone, SlotKind::Anyone);
    let mut slots = CallSlots::new();
    assert_eq!(keys(&slots.place(&people, 3, &talkers, t0)), [2, 3, 4]);
    // 2 and 4 have spoken; 3 never has.
    let t1 = t0 + Duration::from_secs(1);
    talkers.observe_room(&room(&everyone, &[2, 4]), t1);
    talkers.observe_room(&room(&everyone, &[]), t1);
    let t2 = t0 + Duration::from_secs(2);
    talkers.observe_room(&room(&everyone, &[5]), t2);
    let placed = slots.place(&people, 3, &talkers, t2);
    assert_eq!(
        keys(&placed),
        [2, 5, 4],
        "5 takes 3's place; nobody else moves"
    );
}

#[test]
fn at_most_one_swap_every_three_seconds_and_the_wait_is_said() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    let everyone = [2, 3, 4, 5];
    talkers.observe_room(&room(&everyone, &[]), t0);
    let people = contenders(&everyone, SlotKind::Anyone);
    let mut slots = CallSlots::new();
    slots.place(&people, 2, &talkers, t0);
    // 4 starts: of 2 and 3, who never spoke, the later to arrive gives way.
    talkers.observe_room(&room(&everyone, &[4]), t0);
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t0)), [2, 4]);
    // 5 starts a second later: it waits for the hold, and says when.
    let t1 = t0 + Duration::from_secs(1);
    talkers.observe_room(&room(&everyone, &[4, 5]), t1);
    let placed = slots.place(&people, 2, &talkers, t1);
    assert_eq!(keys(&placed), [2, 4]);
    assert_eq!(placed.next_change, Some(t0 + SLOT_SWAP_HOLD));
    let placed = slots.place(&people, 2, &talkers, t0 + SLOT_SWAP_HOLD);
    assert_eq!(
        keys(&placed),
        [5, 4],
        "the quiet one gives way, not the talker"
    );
    assert_eq!(placed.next_change, None);
}

#[test]
fn a_talker_without_a_camera_never_takes_a_camera_s_place_but_a_camera_takes_theirs() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe_room(&room(&[2, 3, 4], &[]), t0);
    let mut people = contenders(&[2], SlotKind::Camera);
    people.extend(contenders(&[3], SlotKind::Voice));
    let mut slots = CallSlots::new();
    talkers.observe_room(&room(&[2, 3, 4], &[3]), t0);
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t0)), [2, 3]);
    // A camera comes on: the voice's spare place is the camera's, even while they talk.
    people.extend(contenders(&[4], SlotKind::Camera));
    let t1 = t0 + Duration::from_secs(1);
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t1)), [2, 4]);
    // Back to waiting, the voice talks on but can't take a camera's place.
    let t9 = t0 + Duration::from_secs(9);
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t9)), [2, 4]);
}

#[test]
fn a_resize_adds_at_the_end_or_drops_who_is_kept_least_never_reshuffling() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    let everyone = [2, 3, 4, 5, 6];
    talkers.observe_room(&room(&everyone, &[]), t0);
    talkers.observe_room(&room(&everyone, &[3]), t0);
    let people = contenders(&everyone, SlotKind::Anyone);
    let mut slots = CallSlots::new();
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t0)), [2, 3]);
    assert_eq!(keys(&slots.place(&people, 4, &talkers, t0)), [2, 3, 4, 5]);
    assert_eq!(
        keys(&slots.place(&people, 4, &talkers, t0)),
        [2, 3, 4, 5],
        "the same room places the same"
    );
    // 2, 4 and 5 never spoke: the last to arrive goes first.
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t0)), [2, 3]);
}

#[test]
fn someone_gone_frees_their_place_and_a_new_call_starts_over() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe_room(&room(&[2, 3, 4], &[]), t0);
    let people = contenders(&[2, 3, 4], SlotKind::Anyone);
    let mut slots = CallSlots::new();
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t0)), [2, 3]);
    talkers.observe_room(&room(&[3, 4], &[]), t0);
    let people = contenders(&[3, 4], SlotKind::Anyone);
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t0)), [3, 4]);
    // Another room: placed afresh, by arrival there.
    let mut other = room(&[4, 3], &[]);
    other.channel = user(101);
    talkers.observe_room(&other, t0);
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t0)), [3, 4]);
}

#[test]
fn a_voice_is_placed_only_while_it_talks_and_a_pause_between_words_moves_nothing() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe_room(&room(&[2, 3, 4], &[]), t0);
    let mut people = contenders(&[2], SlotKind::Camera);
    people.extend(contenders(&[3, 4], SlotKind::Voice));
    let mut slots = CallSlots::new();
    assert_eq!(
        keys(&slots.place(&people, 3, &talkers, t0)),
        [2],
        "quiet voices wait"
    );
    talkers.observe_room(&room(&[2, 3, 4], &[4]), t0);
    assert_eq!(keys(&slots.place(&people, 3, &talkers, t0)), [2, 4]);
    // A pause between words: the place holds, and says when it would run out.
    let t1 = t0 + Duration::from_secs(1);
    talkers.observe_room(&room(&[2, 3, 4], &[]), t1);
    let placed = slots.place(&people, 3, &talkers, t1);
    assert_eq!(keys(&placed), [2, 4]);
    assert_eq!(placed.next_change, Some(t1 + VOICE_SLOT_HOLD));
    let t2 = t1 + Duration::from_millis(500);
    talkers.observe_room(&room(&[2, 3, 4], &[4]), t2);
    assert_eq!(keys(&slots.place(&people, 3, &talkers, t2)), [2, 4]);
    // Quiet past the hold: the place goes.
    talkers.observe_room(&room(&[2, 3, 4], &[]), t2);
    let placed = slots.place(&people, 3, &talkers, t2 + VOICE_SLOT_HOLD);
    assert_eq!(keys(&placed), [2]);
    assert_eq!(placed.next_change, None);
}

#[test]
fn a_handed_over_place_moves_nobody_else() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe_room(&room(&[2, 3, 4, 5], &[]), t0);
    let mut slots = CallSlots::new();
    let all = contenders(&[2, 3, 4, 5], SlotKind::Camera);
    assert_eq!(keys(&slots.place(&all[1..], 3, &talkers, t0)), [3, 4, 5]);
    // 4 is spotlit instead of 2: 2 takes 4's place.
    slots.hand_over(4, 2);
    let without_4: Vec<_> = all.iter().copied().filter(|each| each.key != 4).collect();
    assert_eq!(keys(&slots.place(&without_4, 3, &talkers, t0)), [3, 2, 5]);
    // Handing over to someone already placed changes nothing.
    slots.hand_over(3, 5);
    assert_eq!(keys(&slots.place(&without_4, 3, &talkers, t0)), [3, 2, 5]);
}

#[test]
fn a_voice_holds_its_place_while_it_talks_and_for_the_hold_after() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe_room(&room(&[2, 3], &[2]), t0);
    assert_eq!(voice_hold(&talkers, user(2), t0), VoiceHold::Talking);
    assert_eq!(voice_hold(&talkers, user(3), t0), VoiceHold::Gone);
    let stop = t0 + Duration::from_secs(1);
    talkers.observe_room(&room(&[2, 3], &[]), stop);
    assert_eq!(
        voice_hold(&talkers, user(2), stop + Duration::from_secs(1)),
        VoiceHold::Until(stop + VOICE_SLOT_HOLD)
    );
    assert_eq!(
        voice_hold(&talkers, user(2), stop + VOICE_SLOT_HOLD),
        VoiceHold::Gone
    );
}

#[test]
fn two_starting_together_swap_one_now_and_say_when_the_other_comes() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    let everyone = [2, 3, 4, 5];
    talkers.observe_room(&room(&everyone, &[]), t0);
    let people = contenders(&everyone, SlotKind::Anyone);
    let mut slots = CallSlots::new();
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t0)), [2, 3]);
    // 4 and 5 start in the same view: one swaps in now, the other's swap is due after the hold.
    let t1 = t0 + Duration::from_secs(1);
    talkers.observe_room(&room(&everyone, &[4, 5]), t1);
    let placed = slots.place(&people, 2, &talkers, t1);
    assert_eq!(placed.keys.len(), 2);
    assert_eq!(
        placed
            .keys
            .iter()
            .filter(|key| [4, 5].contains(*key))
            .count(),
        1
    );
    assert_eq!(placed.next_change, Some(t1 + SLOT_SWAP_HOLD));
    // At that time the other swaps in, in place; nothing more is due.
    let placed = slots.place(&people, 2, &talkers, t1 + SLOT_SWAP_HOLD);
    let mut sorted = placed.keys.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, [4, 5]);
    assert_eq!(placed.next_change, None);
}

#[test]
fn nothing_is_due_when_no_swap_is_wanted() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    let everyone = [2, 3, 4];
    talkers.observe_room(&room(&everyone, &[2]), t0);
    let people = contenders(&everyone, SlotKind::Anyone);
    let mut slots = CallSlots::new();
    let placed = slots.place(&people, 2, &talkers, t0);
    assert_eq!(placed.next_change, None, "{placed:?}");
}

#[test]
fn shares_still_swap_in_at_once_after_a_swap() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe_room(&room(&[2, 3, 4, 5], &[]), t0);
    let mut people = contenders(&[2, 3], SlotKind::Camera);
    people.extend(contenders(&[4], SlotKind::Camera));
    let mut slots = CallSlots::new();
    assert_eq!(keys(&slots.place(&people, 2, &talkers, t0)), [2, 3]);
    // 4 starts talking: a camera swap now.
    let t1 = t0 + Duration::from_secs(1);
    talkers.observe_room(&room(&[2, 3, 4, 5], &[4]), t1);
    let placed = slots.place(&people, 2, &talkers, t1);
    assert!(placed.keys.contains(&4));
    // A moment later 5 shares: in at once, the hold notwithstanding.
    people.extend(contenders(&[5], SlotKind::Share));
    let placed = slots.place(&people, 2, &talkers, t1 + Duration::from_millis(500));
    assert!(
        placed.keys.contains(&5) && placed.keys.contains(&4),
        "{placed:?}"
    );
}
