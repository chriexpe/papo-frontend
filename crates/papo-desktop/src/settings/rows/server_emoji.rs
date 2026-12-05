//! Server settings › Emoji (`docs/design.md` §8, Christian 2026-12-03): Add emoji's form at the
//! top (the picture slot, the name as it is written between colons, Add), then the search and
//! the server's custom emoji as a grid of tiles by name, each with a × that asks inside the
//! tile. An animated GIF goes unchanged; any other picture is cut square in the editor and
//! saved at 320 × 320. The search narrows the grid; without it the first [`LISTED_MOST`] show.
//!
//! Owns the rows and which emoji they list; adding and deleting are the shell's
//! (`shell/server_settings_emoji.rs`).

use super::people_list::{LISTED_MOST, search_group};
use super::server::{EmojiFacts, ServerFacts};
use super::{Group, Kind, Row};
use crate::settings::RowId;
use crate::strings;

/// What Add emoji's form shows besides its field and picture.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EmojiForm {
    /// The line under the field.
    pub(crate) note: FormNote,
    /// Add can be pressed: a picture, a name it takes, and no other call running.
    pub(crate) can_add: bool,
    /// The new emoji is being sent.
    pub(crate) busy: bool,
    /// The server holds as many as the backend allows: nothing can be added.
    pub(crate) full: bool,
}

/// Add emoji's line under its field.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FormNote {
    /// How many the server has, or that it is full.
    Count(String),
    /// Why the name typed can't be taken.
    Refused(&'static str),
}

/// One emoji's tile.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EmojiCell {
    pub(crate) id: papo_sdk::Uuid,
    pub(crate) name: String,
    pub(crate) look: crate::emoji_images::EmojiLook,
    /// Its × was pressed: the tile asks before deleting.
    pub(crate) asking: bool,
    /// Its deletion is being sent.
    pub(crate) busy: bool,
    /// No other call runs, so its × can be pressed.
    pub(crate) usable: bool,
}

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
    let add = Group {
        title: None,
        rows: vec![Row {
            id: RowId::CreateEmoji,
            title: strings::server_add_emoji().to_owned(),
            sub: None,
            kind: Kind::EmojiForm(add_form(facts)),
        }],
    };
    if !facts.emoji_known {
        return vec![Group {
            title: None,
            rows: vec![note(
                RowId::EmojiNone,
                strings::server_emoji_loading().to_owned(),
            )],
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
    let mut rows = Vec::new();
    if shown.is_empty() {
        rows.push(note(
            RowId::EmojiNone,
            strings::server_no_emoji().to_owned(),
        ));
    } else {
        let cells = shown.into_iter().map(|emoji| cell(emoji, facts)).collect();
        rows.push(Row {
            id: RowId::EmojiGrid,
            title: strings::server_emoji_count(facts.emoji_count),
            sub: None,
            kind: Kind::EmojiGrid(cells),
        });
        if matching > LISTED_MOST {
            rows.push(note(
                RowId::EmojiMore,
                strings::server_more_emoji(matching - LISTED_MOST),
            ));
        }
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

/// Add emoji's state: its line, and whether Add can be pressed.
pub(crate) fn add_form(facts: &ServerFacts) -> EmojiForm {
    let full = facts.emoji_count >= EMOJI_MOST;
    let name = facts.emoji_name.as_str();
    let refusal = if name.is_empty() {
        None
    } else if name.chars().count() > EMOJI_NAME_MOST {
        Some(strings::server_emoji_name_long())
    } else if !takes_name(name) {
        Some(strings::server_emoji_name_refused())
    } else if taken(&facts.emoji, name) {
        Some(strings::server_emoji_taken())
    } else {
        None
    };
    let note = match (full, refusal) {
        (true, _) => FormNote::Count(strings::server_emoji_full(EMOJI_MOST)),
        (false, Some(why)) => FormNote::Refused(why),
        (false, None) => {
            FormNote::Count(strings::server_add_emoji_sub(facts.emoji_count, EMOJI_MOST))
        }
    };
    EmojiForm {
        note,
        can_add: !full
            && facts.emoji_picked
            && !name.is_empty()
            && refusal.is_none()
            && facts.waiting.is_none(),
        busy: facts.waiting == Some(RowId::CreateEmoji),
        full,
    }
}

/// One emoji's tile: its image, its name, and a × that asks first.
fn cell(emoji: &EmojiFacts, facts: &ServerFacts) -> EmojiCell {
    let row = RowId::ServerEmojiItem(emoji.id);
    EmojiCell {
        id: emoji.id,
        name: emoji.name.clone(),
        look: emoji.look.clone(),
        asking: facts.asking == Some(row),
        busy: facts.waiting == Some(row),
        usable: facts.waiting.is_none(),
    }
}

/// A line the list shows instead of emoji (loading, none match, how many more).
fn note(id: RowId, title: String) -> Row {
    Row {
        id,
        title,
        sub: None,
        kind: Kind::Note,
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
