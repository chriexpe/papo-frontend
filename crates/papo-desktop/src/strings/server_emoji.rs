//! The strings of server settings' Emoji (`docs/design.md` §8) and the image editor's emoji
//! title. The catalog entries are `server.*` and `editor.emoji`. Drafts for Christian's review
//! (2026-12-03): the design drafted none for this page.

use super::{I18N, Key, PluralKey, catalog};

/// "Emoji"
pub(crate) fn server_emoji() -> &'static str {
    text!("server.emoji")
}

/// "Custom emoji"
pub(crate) fn server_emoji_summary() -> &'static str {
    text!("server.emoji_summary")
}

/// "Add emoji"
pub(crate) fn server_add_emoji() -> &'static str {
    text!("server.add_emoji")
}

/// "{{count}} of {{most}} · PNG, JPEG, WebP or GIF"
pub(crate) fn server_add_emoji_sub(count: usize, most: usize) -> String {
    template!("server.add_emoji_sub", "count" => count, "most" => most)
}

/// "The server has its {{most}} emoji: delete one to add another"
pub(crate) fn server_emoji_full(most: usize) -> String {
    template!("server.emoji_full", "most" => most)
}

/// "`name_like_this`"
pub(crate) fn server_emoji_name_placeholder() -> &'static str {
    text!("server.emoji_name_placeholder")
}

/// "No spaces or colons: it's written between colons"
pub(crate) fn server_emoji_name_refused() -> &'static str {
    text!("server.emoji_name_refused")
}

/// "Search emoji"
pub(crate) fn server_search_emoji() -> &'static str {
    text!("server.search_emoji")
}

/// "A name"
pub(crate) fn server_search_emoji_placeholder() -> &'static str {
    text!("server.search_emoji_placeholder")
}

/// "Emoji — {{count}}"
pub(crate) fn server_emoji_count(count: usize) -> String {
    template!("server.emoji_count", "count" => count)
}

/// "No emoji"
pub(crate) fn server_no_emoji() -> &'static str {
    text!("server.no_emoji")
}

/// "And {{count}} more: search to find them"
pub(crate) fn server_more_emoji(count: usize) -> String {
    plural!(
        "server.more_emoji",
        u64::try_from(count).unwrap_or(u64::MAX)
    )
}

/// "Delete {{emoji}}"
pub(crate) fn server_delete_emoji_spoken(emoji: &str) -> String {
    template!("server.delete_emoji_spoken", "emoji" => emoji)
}

/// "Emoji"
pub(crate) fn editor_emoji() -> &'static str {
    text!("editor.emoji")
}

/// "Loading the server's emoji…"
pub(crate) fn server_emoji_loading() -> &'static str {
    text!("server.emoji_loading")
}

/// "An emoji already has this name"
pub(crate) fn server_emoji_taken() -> &'static str {
    text!("server.emoji_taken")
}

/// "Emoji name"
pub(crate) fn server_emoji_name() -> &'static str {
    text!("server.emoji_name")
}

/// "Choose the emoji's picture"
pub(crate) fn server_emoji_choose_picture() -> &'static str {
    text!("server.emoji_choose_picture")
}

/// "Change the emoji's picture"
pub(crate) fn server_emoji_change_picture() -> &'static str {
    text!("server.emoji_change_picture")
}

/// "Delete?"
pub(crate) fn server_emoji_delete_short() -> &'static str {
    text!("server.emoji_delete_short")
}

/// "Up to 32 characters"
pub(crate) fn server_emoji_name_long() -> &'static str {
    text!("server.emoji_name_long")
}
