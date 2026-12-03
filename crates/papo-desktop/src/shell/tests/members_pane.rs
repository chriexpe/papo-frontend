//! The members pane, headless: the listing is posted as the SDK's watch would post it.

use std::sync::Arc;

use imbl::Vector;
use papo_sdk::Generation;
use papo_sdk_ui::{ListedMember, MemberGroups, MemberItem, MemberListing, PresenceMark};

use super::navigation::click;
use super::replying::{conversation, lia};
use super::*;
use crate::member_folds::MemberGroup;
use crate::members_pane::view::{MEMBERS_PANE_KEY, MEMBERS_SHEET_KEY, group_key, member_row_key};
use crate::shell::header::MEMBERS_BUTTON_KEY;

fn person(
    id: Uuid,
    name: &str,
    presence: Option<PresenceMark>,
    status: Option<&str>,
) -> Arc<ListedMember> {
    Arc::new(ListedMember {
        member: Arc::new(MemberItem {
            id,
            username: Some(name.to_owned()),
            nickname: None,
            roles: Vec::new(),
            banned: Some(false),
        }),
        presence,
        status_message: status.map(str::to_owned),
    })
}

/// Online: Lia (Away, with a status) and you; Offline: `offline` people.
fn grouped(me: Uuid, offline: usize) -> MemberGroups {
    let online = Vector::from(vec![
        person(
            lia(),
            "lia",
            Some(PresenceMark::Away),
            Some("de olho no #chat"),
        ),
        person(me, "me", Some(PresenceMark::Available), None),
    ]);
    let offline = (0..offline)
        .map(|n| {
            let id = Uuid::from_u128(0x9000 + n as u128);
            person(
                id,
                &format!("user{n:04}"),
                Some(PresenceMark::Offline),
                None,
            )
        })
        .collect();
    MemberGroups {
        generation: Generation::for_test(1),
        listing: MemberListing::Grouped { online, offline },
    }
}

fn shown(rt: &Runtime<Shell>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn mounted_rows(rt: &Runtime<Shell>) -> usize {
    rt.elements()
        .into_iter()
        .filter(|element| {
            element
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("member-"))
                && !element.exiting
        })
        .count()
}

/// A channel of Lumen on a wide window, polled as the app polls.
fn channel() -> Runtime<Shell> {
    let mut rt = conversation("");
    rt.poll = Some(Shell::poll);
    rt.update(|shell, tx| {
        shell.poll(0.0, tx);
    });
    rt.frame(FRAME_S);
    rt
}

/// [`channel`], its members posted.
fn with_members(offline: usize) -> Runtime<Shell> {
    let mut rt = channel();
    rt.update(move |shell, _tx| {
        let me = shell.members_account().unwrap().user();
        assert!(shell.members.post_for_test(grouped(me, offline)));
    });
    rt.frame(FRAME_S);
    rt
}

#[test]
fn a_channel_on_a_wide_window_shows_its_members_with_exact_counts() {
    let mut rt = with_members(3);
    assert!(shown(&rt, MEMBERS_PANE_KEY));
    let tree = tree(&rt);
    assert!(tree.contains("Online — 2"));
    assert!(tree.contains("Offline — 3"));
    assert!(tree.contains("lia, Away"), "spoken with presence");
    assert!(tree.contains("de olho no #chat"), "the status line");
    assert!(shown(&rt, &member_row_key(lia())));
    assert!(shown(&rt, &member_row_key(Uuid::from_u128(0x9000))));
    // 👥 hides it and the watch stops; Ctrl+U shows it again.
    click(&mut rt, MEMBERS_BUTTON_KEY);
    assert!(!shown(&rt, MEMBERS_PANE_KEY));
    assert_eq!(rt.state.members().watched(), None);
    rt.key(KeyEvent {
        key: Key::Command('u'),
        mods: Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.frame(FRAME_S);
    assert!(shown(&rt, MEMBERS_PANE_KEY));
    assert!(rt.state.members().watched().is_some());
}

#[test]
fn offline_starts_folded_above_a_hundred_and_only_rows_on_screen_are_built() {
    let mut rt = with_members(5_000);
    let tree = tree(&rt);
    assert!(tree.contains("Offline — 5000"));
    assert!(
        !shown(&rt, &member_row_key(Uuid::from_u128(0x9000))),
        "folded"
    );
    click(&mut rt, group_key(MemberGroup::Offline));
    rt.frame(FRAME_S);
    assert!(
        shown(&rt, &member_row_key(Uuid::from_u128(0x9000))),
        "unfolded"
    );
    assert!(
        mounted_rows(&rt) < 100,
        "a virtual list: {} rows built of 5002",
        mounted_rows(&rt)
    );
    click(&mut rt, group_key(MemberGroup::Online));
    rt.frame(FRAME_S);
    assert!(!shown(&rt, &member_row_key(lia())), "Online folds too");
}

#[test]
fn a_row_opens_the_persons_card_beside_it() {
    let mut rt = with_members(3);
    click(&mut rt, &member_row_key(lia()));
    rt.frame(FRAME_S);
    let card = rt
        .state
        .navigation()
        .menu
        .as_ref()
        .and_then(|menu| menu.card.as_ref())
        .map(|card| card.user);
    assert_eq!(card, Some(lia()));
}

#[test]
fn a_narrow_window_grows_a_sheet_that_escape_closes() {
    let mut rt = with_members(3);
    rt.update(|shell, _tx| {
        shell.window_measured(crate::members_pane::WIDE_WINDOW_PT - 200.0);
    });
    rt.frame(FRAME_S);
    assert!(!shown(&rt, MEMBERS_PANE_KEY));
    assert!(!shown(&rt, MEMBERS_SHEET_KEY));
    assert_eq!(
        rt.state.members().watched(),
        None,
        "nothing shows: no watch"
    );
    click(&mut rt, MEMBERS_BUTTON_KEY);
    assert!(shown(&rt, MEMBERS_SHEET_KEY));
    rt.update(|shell, _tx| {
        let me = shell.members_account().unwrap().user();
        shell.members.post_for_test(grouped(me, 3));
    });
    rt.frame(FRAME_S);
    assert!(shown(&rt, &member_row_key(lia())));
    // A row's card is a menu over the sheet: Escape closes it first.
    click(&mut rt, &member_row_key(lia()));
    rt.frame(FRAME_S);
    assert!(rt.state.navigation().menu.is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.state.navigation().menu.is_none());
    assert!(shown(&rt, MEMBERS_SHEET_KEY));
    press(&mut rt, Key::Escape);
    assert!(!shown(&rt, MEMBERS_SHEET_KEY));
}

#[test]
fn without_known_presence_everyone_is_one_list_without_headers_or_marks() {
    let mut rt = channel();
    rt.update(|shell, _tx| {
        let me = shell.members_account().unwrap().user();
        shell.members.post_for_test(MemberGroups {
            generation: Generation::for_test(1),
            listing: MemberListing::Unsorted(Vector::from(vec![
                person(lia(), "lia", None, None),
                person(me, "me", None, None),
            ])),
        });
    });
    rt.frame(FRAME_S);
    assert!(shown(&rt, &member_row_key(lia())));
    assert!(!shown(&rt, group_key(MemberGroup::Online)));
    assert!(!tree(&rt).contains("lia, "), "no presence spoken");
}

#[test]
fn escape_on_the_sheet_gives_the_keyboard_back_to_the_composer() {
    let mut rt = with_members(3);
    rt.update(|shell, _tx| {
        shell.window_measured(crate::members_pane::WIDE_WINDOW_PT - 200.0);
    });
    rt.frame(FRAME_S);
    rt.key(KeyEvent {
        key: Key::Command('u'),
        mods: Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.frame(FRAME_S);
    assert!(shown(&rt, MEMBERS_SHEET_KEY));
    press(&mut rt, Key::Escape);
    assert!(!shown(&rt, MEMBERS_SHEET_KEY));
    let focused = rt
        .elements()
        .into_iter()
        .find(|element| element.focused)
        .and_then(|element| element.key);
    assert_eq!(focused.as_deref(), Some(COMPOSER_KEY));
}
