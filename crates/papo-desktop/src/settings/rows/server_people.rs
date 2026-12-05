//! Server settings › People and moderation (`docs/design.md` §8): Search people, then Members
//! (Ban) and Banned (Unban). The search narrows both lists; without it each shows its first
//! [`LISTED_MOST`](super::people_list::LISTED_MOST) by name.
//!
//! A ban signs the person out and keeps them out until they are let back; it asks inside the
//! row first. The server's owner and the account itself have no Ban: the backend refuses the
//! first, and the second would lock the account out.
//!
//! Owns the rows; changes are the shell's (`shell/server_settings_roles.rs`).

use super::people_list::{listed, people_search, person_row, plain_button};
use super::server::{PersonFacts, ServerFacts};
use super::{Group, PersonButton};
use crate::settings::RowId;
use crate::settings::scope::PeopleList;
use crate::strings;

pub(super) fn of(facts: &ServerFacts) -> Vec<Group> {
    let searching = !facts.search.is_empty();
    let shown = |person: &&PersonFacts| !searching || person.matches(&facts.search);
    let members: Vec<&PersonFacts> = facts
        .people
        .iter()
        .filter(|person| !person.banned)
        .filter(shown)
        .collect();
    let banned: Vec<&PersonFacts> = facts
        .people
        .iter()
        .filter(|person| person.banned)
        .filter(shown)
        .collect();
    let members_total = facts.people.iter().filter(|person| !person.banned).count();
    let banned_total = facts.people.len() - members_total;
    vec![
        people_search(),
        Group {
            title: Some(strings::server_members_count(members_total)),
            rows: listed(PeopleList::Members, &members, |person| {
                member_row(person, facts)
            }),
        },
        Group {
            title: Some(strings::server_banned_count(banned_total)),
            rows: listed(PeopleList::Banned, &banned, |person| {
                person_row(
                    person,
                    RowId::Unban(person.id),
                    plain_button(
                        strings::server_unban(),
                        strings::server_unban_spoken(&person.name),
                        facts.waiting.is_none(),
                    ),
                )
            }),
        },
    ]
}

/// A member's row: Ban, which asks first, unless they are the owner or the account itself
/// (named so, with no button).
fn member_row(person: &PersonFacts, facts: &ServerFacts) -> super::Row {
    if person.owner || person.me {
        let tag = if person.owner {
            strings::server_owner_tag()
        } else {
            strings::server_you()
        };
        let mut row = person_row(
            person,
            RowId::Person(person.id),
            plain_button("", String::new(), false),
        );
        row.kind = super::Kind::Value(tag.to_owned());
        return row;
    }
    let id = RowId::Ban(person.id);
    person_row(
        person,
        id,
        PersonButton {
            label: strings::server_ban().to_owned(),
            spoken: strings::server_ban_spoken(&person.name),
            question: Some(strings::server_ban_question(&person.name)),
            asking: facts.asking == Some(id),
            busy: facts.waiting == Some(id),
            usable: facts.waiting.is_none(),
        },
    )
}
