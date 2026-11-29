//! Roster, summary-batch, profile, DM and block admission; shared fixtures live in the parent.

use super::{
    Admission, AdmissionFault, CacheResource, Diagnostics, OWN, Rejected, Roster, RosterPage, Uuid,
    id, member, page, rejected, roster,
};
use papo_api::wire::{
    BlockListResponse, DirectConversation, DirectConversationList, UserProfile, UserSummary,
};

#[test]
fn a_member_page_without_users_or_has_more_proves_nothing() {
    let log = Diagnostics::default();
    let admission = Admission::for_test(Uuid::from_u128(OWN), &log);
    let cases = [
        page(None, Some(false)),
        page(Some(vec![member(OWN, &[])]), None),
    ];
    for case in cases {
        let error = Roster::new(admission).page(case).rejected();
        assert_eq!(
            error,
            rejected(CacheResource::Members, AdmissionFault::MissingList)
        );
    }
}

#[test]
fn a_members_roles_keep_the_backend_order() {
    let log = Diagnostics::default();
    let users = roster(
        &log,
        vec![member(OWN, &[]), member(7, &[id(9), id(3), id(5)])],
    )
    .unwrap();
    let seven = users
        .iter()
        .find(|user| user.id == Uuid::from_u128(7))
        .unwrap();
    assert_eq!(
        seven.roles,
        Some(vec![
            Uuid::from_u128(9),
            Uuid::from_u128(3),
            Uuid::from_u128(5)
        ])
    );
}

#[test]
fn a_blank_nickname_is_admitted_as_none() {
    let log = Diagnostics::default();
    let mut blank = member(7, &[]);
    blank.nickname = "".into();
    let mut spaces = member(8, &[]);
    spaces.nickname = "  ".into();
    let mut named = member(9, &[]);
    named.nickname = "Lia".into();
    let users = roster(&log, vec![member(OWN, &[]), blank, spaces, named]).unwrap();
    let nickname = |n: u128| {
        users
            .iter()
            .find(|user| user.id == Uuid::from_u128(n))
            .map(|user| user.nickname.clone())
            .unwrap()
    };
    assert_eq!(nickname(7), papo_api::NullableText::Null);
    assert_eq!(nickname(8), papo_api::NullableText::Null);
    assert_eq!(nickname(9), papo_api::NullableText::Value("Lia".into()));
}

#[test]
fn a_partial_roster_is_never_admitted() {
    let log = Diagnostics::default();
    let admission = Admission::for_test(Uuid::from_u128(OWN), &log);
    // "More" with no boundary row, a boundary without an ID, and a repeated cursor.
    let mut nameless = member(7, &[]);
    nameless.id = None;
    for case in [
        page(Some(Vec::new()), Some(true)),
        page(Some(vec![nameless]), Some(true)),
    ] {
        let error = Roster::new(admission).page(case).rejected();
        assert_eq!(
            error,
            rejected(CacheResource::Members, AdmissionFault::Incomplete)
        );
    }
    let mut unparseable_time = member(7, &[]);
    unparseable_time.created_at = Some("yesterday".into());
    let error = Roster::new(admission)
        .page(page(Some(vec![unparseable_time]), Some(true)))
        .rejected();
    assert_eq!(
        error,
        rejected(CacheResource::Members, AdmissionFault::Incomplete)
    );
    // A complete roster that lost the account's own row was truncated somewhere.
    assert_eq!(
        roster(&log, vec![member(7, &[])]).rejected(),
        rejected(CacheResource::Members, AdmissionFault::MissingOwnRow)
    );
}

fn at(value: u128, created_at: &str) -> UserSummary {
    UserSummary {
        created_at: Some(created_at.into()),
        ..member(value, &[])
    }
}

#[test]
fn roster_cursors_must_strictly_advance_in_backend_order() {
    let log = Diagnostics::default();
    let admission = Admission::for_test(Uuid::from_u128(OWN), &log);
    let first = "2026-01-01T00:00:00.5Z";
    // A repeat, an earlier time, and an equal time with a smaller ID all fail to advance.
    // The earlier time sorts after `first` as text, so a string comparison would miss it.
    for (time, value) in [(first, 20), ("2026-01-01T00:00:00Z", 30), (first, 10)] {
        let mut roster = Roster::new(admission);
        let opening = page(Some(vec![at(20, first)]), Some(true));
        assert!(matches!(roster.page(opening), Ok(RosterPage::More(_))));
        let next = page(Some(vec![at(value, time)]), Some(true));
        assert_eq!(
            roster.page(next).rejected(),
            rejected(CacheResource::Members, AdmissionFault::Incomplete),
            "{time} {value}"
        );
    }
    // Strictly later boundaries, by time or by ID at an equal time, complete normally.
    let mut roster = Roster::new(admission);
    let pages = [
        page(Some(vec![at(20, first)]), Some(true)),
        page(Some(vec![at(21, first)]), Some(true)),
        page(Some(vec![at(5, "2026-01-01T00:00:00.500001Z")]), Some(true)),
    ];
    for next in pages {
        assert!(matches!(roster.page(next), Ok(RosterPage::More(_))));
    }
    let last = page(Some(vec![member(OWN, &[])]), Some(false));
    let Ok(RosterPage::Complete(users)) = roster.page(last) else {
        panic!("an advancing roster completes");
    };
    assert_eq!(users.len(), 4);
}

#[test]
fn the_own_member_row_is_security_bearing() {
    let log = Diagnostics::default();
    let mut without_roles = member(OWN, &[]);
    without_roles.roles = None;
    let cases = [
        (vec![without_roles], AdmissionFault::MissingField),
        (
            vec![member(OWN, &[Some(String::new())])],
            AdmissionFault::InvalidId,
        ),
        (
            vec![member(OWN, &[id(9), id(9)])],
            AdmissionFault::DuplicateId,
        ),
        (
            vec![member(OWN, &[]), member(OWN, &[])],
            AdmissionFault::DuplicateId,
        ),
    ];
    for (users, fault) in cases {
        assert_eq!(
            roster(&log, users).rejected(),
            rejected(CacheResource::Members, fault)
        );
    }
    assert_eq!(log.snapshot().dropped_rows, 0);
}

#[test]
fn other_members_malformed_rows_and_labels_are_dropped_with_a_diagnostic() {
    let log = Diagnostics::default();
    let mut blank = member(7, &[]);
    blank.id = Some(String::new());
    let users = vec![
        member(OWN, &[id(9)]),
        blank,
        member(8, &[]),
        member(8, &[]),
        member(10, &[id(9), Some("label".into()), id(11), id(11)]),
        member(12, &[]),
    ];
    let admitted = roster(&log, users).unwrap();
    let ids: Vec<_> = admitted.iter().map(|user| user.id).collect();
    assert_eq!(ids, [OWN, 10, 12].map(Uuid::from_u128));
    let labels: Vec<_> = admitted[1].roles.iter().flatten().copied().collect();
    assert_eq!(labels, vec![Uuid::from_u128(9)]);
    let diagnostics = log.snapshot();
    // One blank row, both copies of the repeated row, one blank and two repeated labels.
    assert_eq!(diagnostics.dropped_rows, 6);
    assert_eq!(diagnostics.rejected_replacements, 0);
    assert_eq!(
        diagnostics.last_dropped.map(|row| row.group),
        Some(CacheResource::Members)
    );
}

#[test]
fn summary_batches_reject_own_row_faults_but_drop_other_malformed_rows() {
    let log = Diagnostics::default();
    let admission = Admission::for_test(Uuid::from_u128(OWN), &log);
    let requested = [
        Uuid::from_u128(7),
        Uuid::from_u128(0xab),
        Uuid::from_u128(OWN),
    ];
    // The signed-in account exists, so its requested row may not be omitted.
    let own_cases = [
        (Vec::new(), AdmissionFault::MissingOwnRow),
        (
            vec![member(OWN, &[]), member(OWN, &[])],
            AdmissionFault::DuplicateId,
        ),
        (
            vec![member(OWN, &[Some(String::new())])],
            AdmissionFault::InvalidId,
        ),
    ];
    for (response, fault) in own_cases {
        assert_eq!(
            admission.summaries(&requested, response).rejected(),
            rejected(CacheResource::Members, fault)
        );
    }
    assert_eq!(
        admission
            .summaries(&requested[..2], vec![member(OWN, &[])])
            .rejected(),
        rejected(CacheResource::Members, AdmissionFault::UnexpectedId)
    );
    // An omitted other user does not exist; that is not a fault.
    assert_eq!(
        admission
            .summaries(&requested[..2], Vec::new())
            .unwrap()
            .present,
        []
    );
    assert_eq!(log.snapshot().dropped_rows, 0);
    let mut uppercase = member(0xab, &[]);
    uppercase.id = uppercase.id.map(|value| value.to_uppercase());
    let response = vec![
        member(OWN, &[]),
        member(8, &[]),
        member(7, &[]),
        member(7, &[]),
        uppercase,
    ];
    let admitted = admission.summaries(&requested, response).unwrap();
    let ids: Vec<_> = admitted.present.iter().map(|user| user.id).collect();
    assert_eq!(ids, vec![Uuid::from_u128(OWN)]);
    // The unrequested row, both repeated rows and the non-canonical row.
    assert_eq!(log.snapshot().dropped_rows, 4);
    assert_eq!(
        admission.event_user("not-a-user").rejected(),
        rejected(CacheResource::Members, AdmissionFault::InvalidId)
    );
}

#[test]
fn a_requested_profile_must_name_the_requested_user_canonically() {
    let log = Diagnostics::default();
    let admission = Admission::for_test(Uuid::from_u128(OWN), &log);
    let profile = |value: Option<String>| UserProfile {
        id: value,
        ..UserProfile::default()
    };
    let requested = Uuid::from_u128(0xab);
    assert!(admission.profile(requested, profile(id(0xab))).is_ok());
    for wrong in [id(7), id(0xab).map(|value| value.to_uppercase()), None] {
        assert_eq!(
            admission.profile(requested, profile(wrong)).rejected(),
            rejected(CacheResource::Profiles, AdmissionFault::UnexpectedId)
        );
    }
}

#[test]
fn dm_and_block_identities_are_security_bearing() {
    let log = Diagnostics::default();
    let admission = Admission::for_test(Uuid::from_u128(OWN), &log);
    let dm = |value, peer: Option<String>| DirectConversation {
        id: Uuid::from_u128(value).to_string(),
        user: UserSummary {
            id: peer,
            ..UserSummary::default()
        },
        ..DirectConversation::default()
    };
    let cases = [
        (
            vec![DirectConversation {
                id: String::new(),
                ..dm(1, id(7))
            }],
            AdmissionFault::InvalidId,
        ),
        (vec![dm(1, None)], AdmissionFault::InvalidId),
        (
            vec![dm(1, id(7)), dm(1, id(8))],
            AdmissionFault::DuplicateId,
        ),
    ];
    for (dms, fault) in cases {
        assert_eq!(
            admission.dms(DirectConversationList { dms }).rejected(),
            rejected(CacheResource::Dms, fault)
        );
    }
    let blocked = |value| UserSummary {
        id: value,
        ..UserSummary::default()
    };
    let cases = [
        (
            vec![blocked(Some(String::new()))],
            AdmissionFault::InvalidId,
        ),
        (
            vec![blocked(id(7)), blocked(id(7))],
            AdmissionFault::DuplicateId,
        ),
    ];
    for (users, fault) in cases {
        assert_eq!(
            admission.blocks(BlockListResponse { users }).rejected(),
            rejected(CacheResource::Blocks, fault)
        );
    }
    assert_eq!(
        admission.dms(DirectConversationList::default()).unwrap(),
        []
    );
    assert_eq!(admission.blocks(BlockListResponse::default()).unwrap(), []);
}
