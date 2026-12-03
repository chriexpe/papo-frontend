//! The lists of people on server settings' pages (`docs/design.md` §8: People and moderation,
//! a role's people): the people search's row, a person's row with its button, and a list held
//! to [`LISTED_MOST`] with a line for the rest, or one for nobody.
//!
//! Owns those rows; which people a page lists and what their buttons do is the page's
//! (`server_roles`, `server_people`).

use super::server::PersonFacts;
use super::{Group, Kind, PersonButton, Row};
use crate::settings::RowId;
use crate::settings::scope::PeopleList;
use crate::strings;

/// The most people a list shows; the search finds the rest.
pub(crate) const LISTED_MOST: usize = 50;

/// A list's search row (people, emoji), named `title`, `placeholder` in its empty field.
pub(crate) fn search_group(title: &str, placeholder: &str) -> Group {
    Group {
        title: None,
        rows: vec![Row {
            id: RowId::ListSearch,
            title: title.to_owned(),
            sub: None,
            kind: Kind::Search(placeholder.to_owned()),
        }],
    }
}

/// The people search's row.
pub(crate) fn people_search() -> Group {
    search_group(
        strings::server_search_people(),
        strings::server_search_people_placeholder(),
    )
}

/// List `list`'s rows for `people`: at most [`LISTED_MOST`] and a line for the rest, or a line
/// for none.
pub(crate) fn listed(
    list: PeopleList,
    people: &[&PersonFacts],
    row: impl Fn(&PersonFacts) -> Row,
) -> Vec<Row> {
    if people.is_empty() {
        return vec![Row {
            id: RowId::PeopleNone(list),
            title: strings::server_nobody().to_owned(),
            sub: None,
            kind: Kind::Note,
        }];
    }
    let mut rows: Vec<Row> = people
        .iter()
        .take(LISTED_MOST)
        .map(|person| row(person))
        .collect();
    if people.len() > LISTED_MOST {
        rows.push(Row {
            id: RowId::PeopleMore(list),
            title: strings::server_more_people(people.len() - LISTED_MOST),
            sub: None,
            kind: Kind::Note,
        });
    }
    rows
}

/// A person's row: their name, @username, and `button` (row `id` runs it).
pub(crate) fn person_row(person: &PersonFacts, id: RowId, button: PersonButton) -> Row {
    Row {
        id,
        title: person.name.clone(),
        sub: person
            .username
            .as_ref()
            .map(|username| format!("@{username}")),
        kind: Kind::Person(button),
    }
}

/// A button that acts at once; it can't be pressed while `usable` is false (a call runs).
pub(crate) fn plain_button(label: &str, spoken: String, usable: bool) -> PersonButton {
    PersonButton {
        label: label.to_owned(),
        spoken,
        question: None,
        asking: false,
        busy: false,
        usable,
    }
}
