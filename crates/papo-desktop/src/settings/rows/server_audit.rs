//! Server settings › Audit log (`docs/design.md` §8): the person search and the filter chips,
//! then the entries grouped by day (Today, Yesterday, then the date), each a sentence and its
//! time, and Load earlier activity while the backend has more.
//!
//! The person and Type filters are matched as the page draws, so a page of records can show
//! none of them: the page then says "No activity matches these filters in these records." and
//! keeps Load earlier activity, rather than claiming there is none.
//!
//! Owns the rows; reading and the view are the shell's (`shell/server_settings_audit.rs`).

use papo_sdk::Uuid;
use papo_sdk_ui::AuditFamily;

use super::people_list::search_group;
use super::server::ServerFacts;
use super::{Group, Kind, Row};
use crate::settings::RowId;
use crate::settings::audit_filter::AuditFilter;
use crate::settings::audit_words::Piece;
use crate::strings;

/// Where the read of the log stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AuditState {
    #[default]
    Loading,
    Failed,
    Ready,
}

/// The Audit log as drawn: what was read, filtered and grouped by day.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AuditView {
    pub(crate) state: AuditState,
    pub(crate) days: Vec<AuditDay>,
    /// The backend has more records past these.
    pub(crate) more: bool,
    /// Those are being read.
    pub(crate) loading_more: bool,
    pub(crate) filter: AuditFilter,
    /// A person is searched for (the search is the panel's list search).
    pub(crate) person: bool,
}

/// What the chips row shows: the filters, whether a person is searched for, and the chosen
/// channel's name.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AuditChips {
    pub(crate) filter: AuditFilter,
    pub(crate) person: bool,
    pub(crate) channel: Option<String>,
}

/// One day's entries.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AuditDay {
    /// "Today", "Yesterday", else the date.
    pub(crate) label: String,
    pub(crate) lines: Vec<AuditLine>,
}

/// One entry as drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AuditLine {
    pub(crate) id: Uuid,
    pub(crate) family: Option<AuditFamily>,
    /// It removed something: red, with a bin.
    pub(crate) removes: bool,
    pub(crate) pieces: Vec<Piece>,
    /// "14:02".
    pub(crate) time: String,
}

pub(super) fn of(facts: &ServerFacts) -> Vec<Group> {
    let view = &facts.audit;
    let mut groups = vec![
        search_group(
            strings::server_audit_search(),
            strings::server_audit_person_placeholder(),
        ),
        Group {
            title: None,
            rows: vec![Row {
                id: RowId::AuditChips,
                title: strings::server_audit().to_owned(),
                sub: None,
                kind: Kind::AuditChips(AuditChips {
                    filter: view.filter,
                    person: view.person,
                    channel: view.filter.channel.map(|id| facts.channel_label(Some(id))),
                }),
            }],
        },
    ];
    match view.state {
        AuditState::Loading => groups.push(note(
            RowId::AuditState,
            strings::server_audit_loading(),
            Kind::Note,
        )),
        AuditState::Failed => groups.push(note(
            RowId::AuditState,
            strings::server_audit_failed(),
            Kind::Action,
        )),
        AuditState::Ready => groups.extend(entries(view)),
    }
    groups
}

/// The day groups, then the line for what isn't shown and Load earlier activity.
fn entries(view: &AuditView) -> Vec<Group> {
    let mut groups: Vec<Group> = view
        .days
        .iter()
        .map(|day| Group {
            title: Some(day.label.clone()),
            rows: day
                .lines
                .iter()
                .map(|line| Row {
                    id: RowId::AuditEntry(line.id),
                    title: spoken(&line.pieces),
                    sub: Some(line.time.clone()),
                    kind: Kind::AuditLine(line.clone()),
                })
                .collect(),
        })
        .collect();
    let mut tail = Vec::new();
    if view.days.is_empty() {
        let filtered = view.filter.any() || view.person;
        let empty = match (filtered, view.more) {
            (true, true) => strings::server_audit_none_here(),
            (true, false) => strings::server_audit_none_filtered(),
            (false, _) => strings::server_audit_none(),
        };
        tail.push(Row {
            id: RowId::AuditState,
            title: empty.to_owned(),
            sub: None,
            kind: Kind::Note,
        });
    }
    if view.more {
        let more = if view.filter.oldest_first {
            strings::server_audit_more_later()
        } else {
            strings::server_audit_more()
        };
        tail.push(Row {
            id: RowId::AuditMore,
            title: more.to_owned(),
            sub: None,
            kind: if view.loading_more {
                Kind::Note
            } else {
                Kind::Action
            },
        });
    }
    if !tail.is_empty() {
        groups.push(Group {
            title: None,
            rows: tail,
        });
    }
    groups
}

/// A line the page shows instead of entries.
fn note(id: RowId, title: &str, kind: Kind) -> Group {
    Group {
        title: None,
        rows: vec![Row {
            id,
            title: title.to_owned(),
            sub: None,
            kind,
        }],
    }
}

/// A sentence's words, as a screen reader and the settings search read them.
pub(crate) fn spoken(pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(|piece| match piece {
            Piece::Text(text) | Piece::Name(text) => text.as_str(),
            Piece::Person { name, .. } | Piece::Channel { name, .. } => name.as_str(),
        })
        .collect()
}
