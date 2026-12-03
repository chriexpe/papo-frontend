//! Server settings › Audit log, headless: entries by day as sentences, the Type chip and the
//! person search narrowing them without reading again, a channel in a sentence filtering by
//! it, and the line a filtered page shows while the backend has more.

use papo_sdk_ui::{AuditDeed, AuditEvent, AuditFamily, Change};

use super::server_roles::on;
use super::*;
use crate::settings::audit_filter::AuditFilter;
use crate::settings::{PageId, RowId};
use crate::shell::server_settings_choices::ServerChoice;

fn event(n: u128, deed: AuditDeed, family: AuditFamily, channel: Option<Uuid>) -> AuditEvent {
    AuditEvent {
        id: Some(Uuid::from_u128(0xA000 + n)),
        at_us: None,
        actor: Some("tomas".into()),
        target: None,
        channel,
        deed,
        family: Some(family),
        removes: false,
    }
}

/// The Audit log with a deleted message in the shown channel and a role created.
fn audit_page(more: bool) -> Runtime<Shell> {
    let mut rt = on(PageId::ServerAudit);
    let channel = rt.state.tabs.shown().unwrap().key.channel;
    let deleted = AuditEvent {
        removes: true,
        ..event(
            1,
            AuditDeed::Message {
                change: Change::Deleted,
                by_webhook: false,
            },
            AuditFamily::Messages,
            Some(channel),
        )
    };
    let role = event(
        2,
        AuditDeed::Role {
            change: Change::Created,
            name: Some("Mods".into()),
        },
        AuditFamily::Roles,
        None,
    );
    rt.update(move |shell, _tx| shell.audit_for_test(vec![deleted, role], more));
    rt.frame(FRAME_S);
    rt
}

fn entry(n: u128) -> String {
    RowId::AuditEntry(Uuid::from_u128(0xA000 + n)).key()
}

fn shown(rt: &Runtime<Shell>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

#[test]
fn entries_show_as_sentences_under_their_day() {
    let rt = audit_page(false);
    assert!(shown(&rt, "settings-nav-ServerAudit"));
    assert!(shown(&rt, &RowId::AuditChips.key()));
    assert!(shown(&rt, &entry(1)) && shown(&rt, &entry(2)));
    let tree = tree(&rt);
    assert!(tree.contains("Today"), "{tree}");
    assert!(tree.contains("deleted a message in #general"), "{tree}");
    assert!(tree.contains("created the role Mods"), "{tree}");
}

#[test]
fn the_type_chip_and_the_person_search_narrow_without_reading_again() {
    let mut rt = audit_page(false);
    rt.update(|shell, tx| {
        shell.server_chosen(ServerChoice::AuditType(Some(AuditFamily::Roles)), tx);
    });
    rt.frame(FRAME_S);
    assert!(!shown(&rt, &entry(1)) && shown(&rt, &entry(2)));
    assert!(shown(
        &rt,
        &RowId::AuditChip(crate::settings::audit_filter::AuditChip::Clear).key()
    ));
    rt.update(|shell, _tx| *shell.server_list_search_mut() = rune::TextEdit::new("@nobody"));
    rt.frame(FRAME_S);
    assert!(!shown(&rt, &entry(2)));
    assert!(tree(&rt).contains("No activity matches these filters."));
    rt.update(|shell, _tx| shell.audit_clear());
    rt.frame(FRAME_S);
    assert!(shown(&rt, &entry(1)) && shown(&rt, &entry(2)));
}

#[test]
fn a_filtered_page_with_more_records_says_so_and_offers_them() {
    let mut rt = audit_page(true);
    rt.update(|shell, _tx| *shell.server_list_search_mut() = rune::TextEdit::new("@nobody"));
    rt.frame(FRAME_S);
    assert!(tree(&rt).contains("No activity matches these filters in these records."));
    assert!(shown(&rt, &RowId::AuditMore.key()));
}

#[test]
fn a_channel_in_a_sentence_filters_by_it() {
    let mut rt = audit_page(false);
    let channel = rt.state.tabs.shown().unwrap().key.channel;
    rt.update(move |shell, _tx| shell.audit_link(&format!("channel:{channel}")));
    let filter: AuditFilter = rt.state.settings().unwrap().audit_filter;
    assert_eq!(filter.channel, Some(channel));
}
