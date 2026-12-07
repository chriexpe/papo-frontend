//! The members pane's groups, from synthetic rosters and presence.

use std::collections::BTreeMap;

use super::*;
use papo_sdk::{Presence, PresenceStatus, Role, RoleSummary, UserSummary};

fn id(n: u128) -> Uuid {
    Uuid::from_u128(0x5000 + n)
}

fn person(n: u128, username: &str, nickname: &str) -> UserSummary {
    UserSummary {
        id: Some(id(n).to_string()),
        username: Some(username.into()),
        nickname: nickname.into(),
        banned: Some(false),
        roles: Some(Vec::new()),
        ..UserSummary::default()
    }
}

fn roster(generation: u64, people: Vec<UserSummary>) -> Arc<ResourceSnapshot> {
    roster_with_roles(generation, Vec::new(), people)
}

fn roster_with_roles(
    generation: u64,
    roles: Vec<Role>,
    people: Vec<UserSummary>,
) -> Arc<ResourceSnapshot> {
    Arc::new(
        ResourceSnapshot::fixture(
            Generation::for_test(generation),
            None,
            Vec::new(),
            roles,
            people,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            id(0),
        )
        .unwrap(),
    )
}

fn presence(n: u128, status: PresenceStatus, message: Option<&str>) -> (Uuid, Presence) {
    (
        id(n),
        Presence {
            user: id(n),
            status,
            status_message: message.map(str::to_owned),
            typing_phrase: None,
        },
    )
}

fn people(generation: u64, known: bool, connected: Vec<(Uuid, Presence)>) -> AccountActivity {
    AccountActivity {
        generation: Generation::for_test(generation),
        live: true,
        presence_known: known,
        presence: connected.into_iter().collect(),
        typing: BTreeMap::new(),
    }
}

fn names(rows: &Vector<Arc<ListedMember>>) -> Vec<String> {
    rows.iter()
        .map(|row| {
            display_name(
                row.member.nickname.as_deref(),
                row.member.username.as_deref(),
            )
            .unwrap_or("?")
            .to_owned()
        })
        .collect()
}

fn grouped(groups: &MemberGroups) -> (&Vector<Arc<ListedMember>>, &Vector<Arc<ListedMember>>) {
    match &groups.listing {
        MemberListing::Grouped { online, offline } => (online, offline),
        other => panic!("not grouped: {other:?}"),
    }
}

fn list(image: &Arc<ResourceSnapshot>, activity: &AccountActivity) -> MemberGroups {
    let mut grouper = Grouper::default();
    grouper.roster(image);
    grouper.groups(image, activity)
}

#[test]
fn away_and_busy_are_online_and_each_group_runs_a_to_z_ignoring_accents_and_case() {
    let image = roster(
        1,
        vec![
            person(0, "me", "Zé"),
            person(1, "bruno", ""),
            person(2, "agata", "Ágata"),
            person(3, "caio", "caio"),
            person(4, "lia", "Lia"),
            person(5, "ana", "Ana"),
        ],
    );
    let activity = people(
        1,
        true,
        vec![
            presence(0, PresenceStatus::Online, None),
            presence(4, PresenceStatus::Away, None),
            presence(3, PresenceStatus::Busy, None),
        ],
    );
    let groups = list(&image, &activity);
    let (online, offline) = grouped(&groups);
    assert_eq!(names(online), ["caio", "Lia", "Zé"]);
    assert_eq!(names(offline), ["Ágata", "Ana", "bruno"]);
    let marks: Vec<_> = online.iter().map(|row| row.presence).collect();
    assert_eq!(
        marks,
        [
            Some(PresenceMark::Busy),
            Some(PresenceMark::Away),
            Some(PresenceMark::Available)
        ]
    );
    assert!(
        offline
            .iter()
            .all(|row| row.presence == Some(PresenceMark::Offline))
    );
}

#[test]
fn banned_members_are_left_out_and_each_member_is_listed_once() {
    let mut banned = person(2, "spam", "");
    banned.banned = Some(true);
    let image = roster(1, vec![person(0, "me", ""), banned, person(1, "lia", "")]);
    let groups = list(
        &image,
        &people(1, true, vec![presence(2, PresenceStatus::Online, None)]),
    );
    let (online, offline) = grouped(&groups);
    assert!(
        online.is_empty(),
        "a banned person online is still left out"
    );
    assert_eq!(names(offline), ["lia", "me"]);
}

#[test]
fn without_known_presence_everyone_is_listed_a_to_z_without_marks() {
    let image = roster(1, vec![person(1, "lia", ""), person(0, "me", "")]);
    let connected = || vec![presence(1, PresenceStatus::Away, None)];
    for activity in [
        people(1, false, connected()),
        AccountActivity {
            live: false,
            ..people(1, false, Vec::new())
        },
        people(2, true, connected()),
    ] {
        let groups = list(&image, &activity);
        let MemberListing::Unsorted(rows) = &groups.listing else {
            panic!("grouped without known presence: {:?}", groups.listing);
        };
        assert_eq!(names(rows), ["lia", "me"]);
        assert!(rows.iter().all(|row| row.presence.is_none()));
    }
}

#[test]
fn no_roster_yet_is_loading() {
    let image = roster(1, Vec::new());
    let groups = list(&image, &people(1, true, Vec::new()));
    assert!(matches!(groups.listing, MemberListing::Loading));
}

#[test]
fn the_status_line_is_the_live_phrase_while_connected_else_the_saved_one() {
    let mut lia = person(1, "lia", "");
    lia.status_message = "saved".into();
    let mut bia = person(2, "bia", "");
    bia.status_message = "  ".into();
    let image = roster(1, vec![lia, bia, person(0, "me", "")]);
    let offline = list(&image, &people(1, true, Vec::new()));
    let (_, rows) = grouped(&offline);
    let status: Vec<_> = rows.iter().map(|row| row.status_message.clone()).collect();
    assert_eq!(status, [None, Some("saved".to_owned()), None]);
    let connected = list(
        &image,
        &people(
            1,
            true,
            vec![presence(1, PresenceStatus::Busy, Some("live"))],
        ),
    );
    let (rows, _) = grouped(&connected);
    assert_eq!(rows[0].status_message.as_deref(), Some("live"));
}

#[test]
fn a_role_colour_reaches_its_holders_rows() {
    let mut lia = person(1, "lia", "");
    lia.roles = Some(vec![RoleSummary {
        id: Some(id(90).to_string()),
        name: Some("Mod".into()),
        color: Some("#ff0000".into()),
    }]);
    let mut mod_role = Role {
        id: Some(id(90).to_string()),
        name: Some("Mod".into()),
        color: Some("#ff0000".into()),
        ..Role::default()
    };
    mod_role.permissions.get_or_insert_default();
    let image = roster_with_roles(1, vec![mod_role], vec![lia, person(0, "me", "")]);
    let groups = list(&image, &people(1, true, Vec::new()));
    let (_, offline) = grouped(&groups);
    assert_eq!(offline[0].member.name_colour(), Some([0xff, 0, 0]));
    assert_eq!(offline[1].member.name_colour(), None);
}

#[test]
fn a_presence_change_moves_one_row_and_keeps_every_other_row() {
    let everyone: Vec<_> = (0..10_000)
        .map(|n| person(n, &format!("user{n:05}"), ""))
        .collect();
    let image = roster(1, everyone);
    let mut grouper = Grouper::default();
    assert!(grouper.roster(&image));
    let before = grouper.groups(&image, &people(1, true, Vec::new()));
    // A presence event reaches only `groups`: the roster image is unchanged, so no sort.
    assert!(
        !grouper.roster(&image),
        "an unchanged roster is not sorted again"
    );
    let after = grouper.groups(
        &image,
        &people(1, true, vec![presence(42, PresenceStatus::Online, None)]),
    );
    let (_, old_offline) = grouped(&before);
    let (online, offline) = grouped(&after);
    assert_eq!(names(online), ["user00042"]);
    assert_eq!(offline.len(), 9_999);
    let kept = offline
        .iter()
        .filter(|row| {
            old_offline
                .iter()
                .any(|old| old.member.id == row.member.id && Arc::ptr_eq(old, row))
        })
        .count();
    assert_eq!(kept, 9_999, "every unmoved row keeps its Arc");
    assert!(Arc::ptr_eq(&online[0].member, &old_offline[42].member));
    assert!(!same(&before, &after));
    let again = grouper.groups(
        &image,
        &people(1, true, vec![presence(42, PresenceStatus::Online, None)]),
    );
    assert!(
        same(&after, &again),
        "an unchanged view is not published again"
    );
}

#[test]
fn a_rename_takes_the_new_place_and_a_new_connection_lists_afresh() {
    let image = roster(
        1,
        vec![
            person(0, "me", ""),
            person(1, "lia", ""),
            person(2, "bia", ""),
        ],
    );
    let mut grouper = Grouper::default();
    grouper.roster(&image);
    let first = grouper.groups(&image, &people(1, true, Vec::new()));
    assert_eq!(names(grouped(&first).1), ["bia", "lia", "me"]);
    let renamed = roster(
        1,
        vec![
            person(0, "me", ""),
            person(1, "lia", "Aline"),
            person(2, "bia", ""),
        ],
    );
    grouper.roster(&renamed);
    let second = grouper.groups(&renamed, &people(1, true, Vec::new()));
    let (_, offline) = grouped(&second);
    assert_eq!(names(offline), ["Aline", "bia", "me"]);
    assert!(Arc::ptr_eq(&offline[1], &grouped(&first).1[0]), "bia kept");
    let next = roster(2, vec![person(0, "me", ""), person(2, "bia", "")]);
    grouper.roster(&next);
    let third = grouper.groups(&next, &people(2, true, Vec::new()));
    assert_eq!(third.generation, Generation::for_test(2));
    assert_eq!(names(grouped(&third).1), ["bia", "me"]);
}

#[test]
fn typing_alone_moves_no_one() {
    let mut typing = people(1, true, vec![presence(1, PresenceStatus::Online, None)]);
    let quiet = typing.clone();
    typing.typing.insert(
        id(70),
        vec![crate::TypingItem {
            user: id(1),
            phrase: None,
        }],
    );
    assert!(same_presence(&quiet, &typing));
    let away = people(1, true, vec![presence(1, PresenceStatus::Away, None)]);
    assert!(!same_presence(&quiet, &away));
    assert!(!same_presence(&quiet, &people(1, false, Vec::new())));
}

#[test]
fn a_ban_alone_lists_the_roster_again_without_waiting_for_presence() {
    use futures_util::FutureExt;

    let everyone = vec![
        person(0, "me", ""),
        person(1, "lia", ""),
        person(2, "spam", ""),
    ];
    let image = roster(1, everyone.clone());
    let (publish, mut resources) = watch::channel(Arc::clone(&image));
    resources.borrow_and_update();
    let mut grouper = Grouper::default();
    grouper.roster(&image);
    let activity = people(1, true, Vec::new());
    let first = Arc::new(grouper.groups(&image, &activity));
    assert_eq!(names(grouped(&first).1), ["lia", "me", "spam"]);
    let mut listings = Box::pin(changes(
        (stream::pending::<AccountActivity>(), resources),
        grouper,
        (image, activity),
        first,
    ));
    // The roster alone changes: spam is banned, and no presence event follows.
    let mut banned = everyone;
    banned[2].banned = Some(true);
    publish.send(roster(1, banned)).unwrap();
    let next = listings
        .next()
        .now_or_never()
        .flatten()
        .expect("the ban lists the roster again at once");
    assert_eq!(names(grouped(&next).1), ["lia", "me"]);
}

mod workload {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tests/fixtures/roster/workload.rs"
    ));
}

#[tokio::test]
#[ignore = "large-roster workload"]
async fn scaling_member_presence_projection() {
    measure_groups(false);
}

#[tokio::test]
#[ignore = "large-roster workload"]
async fn scaling_member_typing_projection() {
    measure_groups(true);
}

fn measure_groups(typing: bool) {
    use futures_util::FutureExt;
    let size = workload::size();
    let image = roster(
        1,
        (0..size)
            .map(|n| person(n as u128, &format!("person{n:05}"), ""))
            .collect(),
    );
    let mut people = people(
        1,
        true,
        (0..size)
            .filter(|n| n % 2 == 0)
            .map(|n| presence(n as u128, PresenceStatus::Online, Some("a status")))
            .collect(),
    );
    let mut grouper = Grouper::default();
    grouper.roster(&image);
    let first = Arc::new(grouper.groups(&image, &people));
    let (_publish, resources) = watch::channel(Arc::clone(&image));
    let (send, input) = tokio::sync::mpsc::unbounded_channel();
    let events = Box::pin(stream::unfold(input, |mut input| async move {
        let next = input.recv().await?;
        Some((next, input))
    }));
    let mut listings = Box::pin(changes(
        (events, resources),
        grouper,
        (image, people.clone()),
        first,
    ));
    workload::measure(|tick| {
        if typing {
            let channel = id(1);
            if tick % 2 == 0 {
                people.typing.insert(
                    channel,
                    vec![crate::TypingItem {
                        user: id(3),
                        phrase: None,
                    }],
                );
            } else {
                people.typing.remove(&channel);
            }
            send.send(people.clone()).unwrap();
            assert!(
                listings.next().now_or_never().is_none(),
                "typing never publishes a roster"
            );
            return;
        }
        let (id, value) = presence(1, PresenceStatus::Busy, Some("a new status"));
        if tick % 2 == 0 {
            people.presence.insert(id, value);
        } else {
            people.presence.remove(&id);
        }
        send.send(people.clone()).unwrap();
        let next = listings
            .next()
            .now_or_never()
            .flatten()
            .expect("changed member grouped");
        let (online, offline) = grouped(&next);
        assert_eq!(online.len() + offline.len(), size);
        std::hint::black_box(next);
    });
}

#[test]
fn coalesced_presence_edits_match_full_grouping_and_preserve_unaffected_rows() {
    let image = roster(
        1,
        (0..128)
            .map(|n| person(n, &format!("name{n:03}"), ""))
            .collect(),
    );
    let mut previous = people(1, true, vec![presence(3, PresenceStatus::Online, None)]);
    let mut grouper = Grouper::default();
    grouper.roster(&image);
    let mut last = grouper.groups(&image, &previous);
    let untouched = Arc::clone(&grouped(&last).0[0]);
    // Both single-branch diffs and a bulk snapshot can arrive after watch coalescing.
    for wave in [vec![7, 9], vec![9], (10..100).collect()] {
        let mut next = previous.clone();
        for n in wave {
            let (id, state) = presence(n, PresenceStatus::Away, Some("live status"));
            if next.presence.remove(&id).is_none() {
                next.presence.insert(id, state);
            }
        }
        let groups = grouper
            .changed_presence(&image, &previous, &next, &last)
            .unwrap();
        let rebuilt = list(&image, &next);
        assert_eq!(grouped(&groups), grouped(&rebuilt));
        assert!(Arc::ptr_eq(&grouped(&groups).0[0], &untouched));
        last = groups;
        previous = next;
    }
    let mut phrase = previous.clone();
    let user = id(3);
    phrase.presence.get_mut(&user).unwrap().typing_phrase = Some("typing".into());
    assert!(
        grouper
            .changed_presence(&image, &previous, &phrase, &last)
            .is_none()
    );
    let stale = AccountActivity {
        generation: Generation::for_test(2),
        ..phrase
    };
    let reset = grouper
        .changed_presence(&image, &previous, &stale, &last)
        .unwrap();
    assert!(matches!(reset.listing, MemberListing::Unsorted(_)));
}
