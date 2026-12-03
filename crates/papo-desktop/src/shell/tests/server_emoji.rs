//! Server settings › Emoji, headless: Add emoji's form above the server's emoji as tiles by
//! name, the search narrowing them, a tile's × asking inside it, and the form refusing a name
//! that can't be written between colons or is taken.

use std::sync::Arc;

use papo_sdk::{CustomEmoji, EmojiCatalog};

use super::server_roles::on;
use super::*;
use crate::settings::{PageId, RowId};

fn shown(rt: &Runtime<Shell>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn emoji(n: u128, name: &str) -> CustomEmoji {
    CustomEmoji {
        id: Uuid::from_u128(0xE100 + n),
        name: name.to_owned(),
        format: "png".to_owned(),
        created_at: format!("2026-01-01T00:00:0{n}Z"),
    }
}

/// Server settings on Emoji, the account's catalog holding `party`, `blob` and `zap`.
fn emoji_page() -> Runtime<Shell> {
    let mut rt = on(PageId::ServerRoles);
    rt.update(|shell, tx| {
        let account = shell.tabs.shown().unwrap().key.account;
        shell.activity.entry(account).or_default().emojis = Some(Arc::new(EmojiCatalog {
            revision: 1,
            emojis: vec![emoji(1, "party"), emoji(2, "blob"), emoji(3, "zap")],
        }));
        shell.settings_page(PageId::ServerEmoji, tx);
    });
    rt.frame(FRAME_S);
    rt
}

fn item(n: u128) -> String {
    RowId::ServerEmojiItem(Uuid::from_u128(0xE100 + n)).key()
}

#[test]
fn the_server_s_emoji_show_as_tiles_by_name_under_the_add_form() {
    let rt = emoji_page();
    assert!(shown(&rt, "settings-nav-ServerEmoji"));
    assert!(shown(&rt, &format!("{}-picture", RowId::CreateEmoji.key())));
    assert!(shown(&rt, &format!("{}-field", RowId::CreateEmoji.key())));
    assert!(shown(&rt, &RowId::EmojiGrid.key()));
    for n in 1..=3 {
        assert!(shown(&rt, &item(n)));
    }
    let tree = tree(&rt);
    assert!(tree.contains("Emoji — 3"), "{tree}");
    let blob = tree.find(":blob:").unwrap();
    let party = tree.find(":party:").unwrap();
    assert!(blob < party, "A–Z by name");
}

#[test]
fn the_search_narrows_the_tiles_and_a_tile_s_x_asks_inside_it() {
    let mut rt = emoji_page();
    rt.update(|shell, _tx| {
        *shell.server_list_search_mut() = rune::TextEdit::new("par");
    });
    rt.frame(FRAME_S);
    assert!(shown(&rt, &item(1)));
    assert!(!shown(&rt, &item(2)));
    navigation::click(&mut rt, &format!("{}-remove", item(1)));
    assert!(shown(&rt, &format!("{}-confirm", item(1))));
    assert!(shown(&rt, &format!("{}-cancel", item(1))));
    assert!(tree(&rt).contains("Delete?"));
    navigation::click(&mut rt, &format!("{}-cancel", item(1)));
    assert!(!shown(&rt, &format!("{}-confirm", item(1))));
}

/// Types `name` in Add emoji's field.
fn type_name(rt: &mut Runtime<Shell>, name: &'static str) {
    rt.update(move |shell, _tx| *shell.server_emoji_name_mut() = rune::TextEdit::new(name));
    rt.frame(FRAME_S);
}

#[test]
fn a_name_with_a_space_or_a_colon_says_why_under_the_field() {
    let mut rt = emoji_page();
    type_name(&mut rt, "two words");
    assert!(tree(&rt).contains("No spaces or colons"));
    type_name(&mut rt, "a:b");
    assert!(tree(&rt).contains("No spaces or colons"));
}

#[test]
fn a_name_another_emoji_has_is_refused() {
    let mut rt = emoji_page();
    type_name(&mut rt, "party");
    assert!(tree(&rt).contains("An emoji already has this name"));
}

#[test]
fn add_without_a_picture_sends_nothing() {
    let mut rt = emoji_page();
    type_name(&mut rt, "wave");
    rt.update(Shell::add_emoji);
    rt.frame(FRAME_S);
    assert!(rt.state.settings().unwrap().waiting.is_none());
}

#[test]
fn before_the_catalog_comes_the_page_says_it_is_loading() {
    let mut rt = on(PageId::ServerRoles);
    rt.update(|shell, tx| shell.settings_page(PageId::ServerEmoji, tx));
    rt.frame(FRAME_S);
    assert!(tree(&rt).contains("Loading the server's emoji"));
    assert!(!shown(&rt, &RowId::CreateEmoji.key()));
}

#[test]
fn a_picture_that_cannot_be_used_marks_the_form_and_keeps_the_name() {
    let mut rt = emoji_page();
    type_name(&mut rt, "wave");
    rt.update(|shell, _tx| {
        let account = shell.tabs.shown().unwrap().key.account;
        shell.emoji_unusable_for_test(account);
    });
    rt.frame(FRAME_S);
    let panel = rt.state.settings().unwrap();
    assert_eq!(panel.failed_row(), Some(RowId::CreateEmoji));
    assert_eq!(panel.emoji_draft.name.text, "wave");
}
