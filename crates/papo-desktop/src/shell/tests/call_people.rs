//! The people list in the shell, headless (`docs/design.md` §17.12): the strip's "+n" opens it
//! beside itself, talkers first and then A–Z; a row turns it into the person's menu in the call
//! you're in, or their profile card outside it; and the call pill says how many are in the call.

use papo_sdk::{CallPhase, LocalAudio};
use rune::Runtime;

use super::calls::{hangout, lumen, open_hangout, with_room};
use super::navigation::click;
use super::{FRAME_S, Shell, tree};
use crate::call::fixtures::{active, user};
use crate::call_card::person_menu::VOLUME_KEY;
use crate::call_people::people_row_key;
use crate::call_stage::strip::STRIP_MORE_KEY;
use crate::menu::MENU_KEY;

/// Eleven people in hangout, person 9 talking, its stage open from Lumen.
fn crowded() -> Runtime<Shell> {
    let (mut rt, _inbox) = with_room(&[2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], &[9]);
    open_hangout(&mut rt);
    // The strip's parts are measured at the first layout, the count follows at the next.
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    rt
}

/// The rows' order in the open list, top to bottom, by person number.
fn listed_rows(rt: &Runtime<Shell>, people: &[u128]) -> Vec<u128> {
    let mut rows: Vec<(f32, u128)> = people
        .iter()
        .filter_map(|&n| {
            let key = people_row_key(user(n));
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key.as_str()))
                .map(|element| (element.rect[1], n))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, n)| n).collect()
}

#[test]
fn the_strip_s_more_opens_the_people_list_talkers_first_then_a_to_z() {
    let mut rt = crowded();
    assert!(
        tree(&rt).contains("more, opens the people list"),
        "{}",
        tree(&rt)
    );
    click(&mut rt, STRIP_MORE_KEY);
    rt.frame(FRAME_S);
    assert!(rt.find(MENU_KEY).is_some(), "the list opened");
    assert!(tree(&rt).contains("People in the call"), "{}", tree(&rt));
    // p9 talks; the rest by name: p10, p11, p12, p2, …
    let rows = listed_rows(&rt, &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    assert_eq!(rows.first(), Some(&9), "{rows:?}");
    assert_eq!(rows.get(1..4), Some(&[10, 11, 12][..]), "{rows:?}");
}

#[test]
fn outside_the_call_a_row_turns_the_list_into_the_person_s_card() {
    let mut rt = crowded();
    // No SDK here posts hangout's timeline, and the poll closes a card whose timeline isn't
    // shown: this test reads the card before any poll.
    rt.poll = None;
    click(&mut rt, STRIP_MORE_KEY);
    rt.frame(FRAME_S);
    click(&mut rt, &people_row_key(user(9)));
    rt.frame(FRAME_S);
    let menu = rt.state.nav.menu.as_ref().expect("a menu is open");
    assert!(menu.call_people.is_none(), "the list is gone");
    assert_eq!(menu.card.as_ref().map(|card| card.user), Some(user(9)));
}

#[test]
fn in_the_call_a_row_turns_the_list_into_the_person_s_menu() {
    let mut rt = crowded();
    let others: Vec<u128> = (2..=12).collect();
    let call = active(
        lumen(),
        7,
        hangout(),
        CallPhase::Connected,
        LocalAudio::Live,
        &others,
        &[],
    );
    rt.update(move |shell, tx| {
        shell.client_call_posted(Some(call), tx);
    });
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    click(&mut rt, STRIP_MORE_KEY);
    rt.frame(FRAME_S);
    click(&mut rt, &people_row_key(user(4)));
    rt.frame(FRAME_S);
    let menu = rt.state.nav.menu.as_ref().expect("a menu is open");
    assert_eq!(menu.call_person.map(|person| person.user), Some(user(4)));
    assert!(rt.find(VOLUME_KEY).is_some(), "their volume shows");
}

#[test]
fn the_list_closes_once_nobody_is_left_in_the_call() {
    let mut rt = crowded();
    click(&mut rt, STRIP_MORE_KEY);
    rt.frame(FRAME_S);
    let empty = crate::call::fixtures::account_view(
        &[(hangout(), Vec::new())],
        &[(hangout(), papo_sdk_ui::VoiceCapability::Allowed)],
    );
    rt.update(move |shell, tx| {
        shell.call_account_posted(lumen(), Some(empty), tx);
    });
    rt.frame(FRAME_S);
    assert!(rt.state.nav.menu.is_none(), "the list closed");
}

#[test]
fn the_call_pill_says_how_many_are_in_the_call_after_its_name() {
    let (mut rt, _inbox) = with_room(&[2, 3], &[]);
    super::calls::post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    rt.frame(FRAME_S);
    // The name slot is measured with its count: you and persons 2 and 3.
    assert!(
        rt.state
            .calls
            .slots
            .keys()
            .any(|slot| slot.ends_with(":hangout:3")),
        "{:?}",
        rt.state.calls.slots
    );
}

/// The middle of element `key`.
fn centre_of(rt: &Runtime<Shell>, key: &str) -> (f32, f32) {
    let rect = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .expect("the element is drawn")
        .rect;
    (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0)
}

/// Hangout's room seen from Lumen, with `talking` among persons 2 to 12.
fn room_talking(rt: &mut Runtime<Shell>, talking: &[u128]) {
    let members = (2..=12)
        .map(|n| crate::call::fixtures::member(n, talking.contains(&n), n % 2 == 0))
        .collect();
    let view = crate::call::fixtures::account_view(
        &[(hangout(), members)],
        &[(hangout(), papo_sdk_ui::VoiceCapability::Allowed)],
    );
    rt.update(move |shell, tx| {
        shell.call_account_posted(lumen(), Some(view), tx);
    });
    rt.frame(FRAME_S);
}

#[test]
fn the_list_holds_its_order_under_the_pointer_and_takes_it_up_once_the_pointer_leaves() {
    let mut rt = crowded();
    click(&mut rt, STRIP_MORE_KEY);
    rt.frame(FRAME_S);
    let everyone: Vec<u128> = (2..=12).collect();
    let (x, y) = centre_of(&rt, &people_row_key(user(10)));
    rt.pointer_move(x, y);
    rt.frame(FRAME_S);
    // Person 5 starts talking: under the pointer, nobody moves.
    room_talking(&mut rt, &[9, 5]);
    let held = listed_rows(&rt, &everyone);
    assert_eq!(held.get(..2), Some(&[9, 10][..]), "{held:?}");
    // The pointer leaves: talkers first again.
    rt.pointer_move(1.0, 1.0);
    rt.frame(FRAME_S);
    assert!(!rt.state.call.order_held(), "let go");
    rt.frame(FRAME_S);
    let rows = listed_rows(&rt, &everyone);
    assert_eq!(rows.get(..2), Some(&[5, 9][..]), "{rows:?}");
}

#[test]
fn the_list_closes_once_its_more_goes() {
    let mut rt = crowded();
    click(&mut rt, STRIP_MORE_KEY);
    rt.frame(FRAME_S);
    let few = crate::call::fixtures::account_view(
        &[(
            hangout(),
            vec![
                crate::call::fixtures::member(2, false, false),
                crate::call::fixtures::member(3, false, false),
            ],
        )],
        &[(hangout(), papo_sdk_ui::VoiceCapability::Allowed)],
    );
    rt.poll = Some(Shell::poll);
    rt.update(move |shell, tx| {
        shell.call_account_posted(lumen(), Some(few), tx);
    });
    for _ in 0..3 {
        rt.frame(FRAME_S);
    }
    assert!(rt.state.nav.menu.is_none(), "everyone fits: the list went");
}
