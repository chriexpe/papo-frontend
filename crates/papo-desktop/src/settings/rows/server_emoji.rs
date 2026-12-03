//! Server settings › Emoji (`docs/design.md` §8): Add emoji, then the server's custom emoji by
//! name, each with its image and Delete. Add emoji takes the name (as it is written, `:name:`);
//! saving it opens the file chooser. A GIF the backend takes as it is goes unchanged, its
//! animation kept; any other picture opens the editor, cropped square and saved at 320 × 320
//! (Christian, 2026-12-03). The search narrows the list; without it the first
//! [`LISTED_MOST`] show.
//!
//! Owns the rows and which emoji they list; adding and deleting are the shell's
//! (`shell/server_settings_emoji.rs`).

use super::people_list::{LISTED_MOST, search_group};
use super::server::{EmojiFacts, ServerFacts};
use super::{Group, Kind, PersonButton, Row};
use crate::settings::RowId;
use crate::strings;

/// The longest name the backend takes for an emoji.
pub(crate) const EMOJI_NAME_MOST: usize = 32;

/// The most custom emoji a server holds (the backend's limit).
pub(crate) const EMOJI_MOST: usize = 500;

/// Whether `name` is taken by one of `emoji` (the backend keeps names unique).
pub(crate) fn taken(emoji: &[EmojiFacts], name: &str) -> bool {
    let name = name.trim();
    emoji.iter().any(|emoji| emoji.name == name)
}

/// Whether `name` can be an emoji's: something to write between colons, so no spaces, control
/// characters or colons (`papo-sdk-ui` reads `:name:` up to the next colon or space).
pub(crate) fn takes_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && !name
            .chars()
            .any(|c| c == ':' || c.is_whitespace() || c.is_control())
}

/// Emoji `emoji` the list shows for the search `query` (folded): those whose name has it, in
/// the list's order, at most [`LISTED_MOST`]. Also what the shell fetches images for.
pub(crate) fn listed<'a>(
    emoji: impl IntoIterator<Item = &'a EmojiFacts>,
    query: &str,
) -> Vec<&'a EmojiFacts> {
    emoji
        .into_iter()
        .filter(|emoji| {
            query.is_empty() || crate::settings::search::fold(&emoji.name).contains(query)
        })
        .take(LISTED_MOST)
        .collect()
}

pub(super) fn of(facts: &ServerFacts) -> Vec<Group> {
    let full = facts.emoji_count >= EMOJI_MOST;
    let add = Group {
        title: None,
        rows: vec![Row {
            id: RowId::CreateEmoji,
            title: strings::server_add_emoji().to_owned(),
            sub: Some(if full {
                strings::server_emoji_full(EMOJI_MOST)
            } else {
                strings::server_add_emoji_sub(facts.emoji_count, EMOJI_MOST)
            }),
            kind: Kind::Text {
                value: None,
                placeholder: strings::server_emoji_name_placeholder().to_owned(),
                most: EMOJI_NAME_MOST,
                editable: !full,
            },
        }],
    };
    if !facts.emoji_known {
        return vec![Group {
            title: None,
            rows: vec![Row {
                id: RowId::EmojiNone,
                title: strings::server_emoji_loading().to_owned(),
                sub: None,
                kind: Kind::Note,
            }],
        }];
    }
    let shown = listed(facts.emoji.iter(), &facts.search);
    let matching = facts
        .emoji
        .iter()
        .filter(|emoji| {
            facts.search.is_empty()
                || crate::settings::search::fold(&emoji.name).contains(facts.search.as_str())
        })
        .count();
    let mut rows: Vec<Row> = shown
        .into_iter()
        .map(|emoji| emoji_row(emoji, facts))
        .collect();
    if rows.is_empty() {
        rows.push(Row {
            id: RowId::EmojiNone,
            title: strings::server_no_emoji().to_owned(),
            sub: None,
            kind: Kind::Note,
        });
    } else if matching > LISTED_MOST {
        rows.push(Row {
            id: RowId::EmojiMore,
            title: strings::server_more_emoji(matching - LISTED_MOST),
            sub: None,
            kind: Kind::Note,
        });
    }
    vec![
        add,
        search_group(
            strings::server_search_emoji(),
            strings::server_search_emoji_placeholder(),
        ),
        Group {
            title: Some(strings::server_emoji_count(facts.emoji_count)),
            rows,
        },
    ]
}

/// An emoji's row: its image, `:name:`, and Delete, which asks first.
fn emoji_row(emoji: &EmojiFacts, facts: &ServerFacts) -> Row {
    let id = RowId::ServerEmojiItem(emoji.id);
    let written = format!(":{}:", emoji.name);
    Row {
        id,
        title: written.clone(),
        sub: None,
        kind: Kind::EmojiItem {
            look: emoji.look.clone(),
            button: PersonButton {
                label: strings::server_delete().to_owned(),
                spoken: strings::server_delete_emoji_spoken(&written),
                question: Some(strings::server_delete_emoji_question(&written)),
                asking: facts.asking == Some(id),
                busy: facts.waiting == Some(id),
                usable: facts.waiting.is_none(),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::takes_name;

    #[test]
    fn an_emoji_name_is_what_can_be_written_between_colons() {
        assert!(takes_name("party_parrot"));
        assert!(takes_name("café"));
        assert!(!takes_name("two words"));
        assert!(!takes_name("a:b"));
        assert!(!takes_name("  "));
    }
}
