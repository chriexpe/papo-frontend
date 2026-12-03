//! Server settings › Emoji, headless: the server's emoji by name with their count, the search
//! narrowing them, Delete asking first, and Add emoji refusing a name that can't be written
//! between colons.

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
fn the_server_s_emoji_show_by_name_with_their_count() {
    let rt = emoji_page();
    assert!(shown(&rt, "settings-nav-ServerEmoji"));
    assert!(shown(&rt, &RowId::CreateEmoji.key()));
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
fn the_search_narrows_the_emoji_and_delete_asks_first() {
    let mut rt = emoji_page();
    rt.update(|shell, _tx| {
        *shell.server_list_search_mut() = rune::TextEdit::new("par");
    });
    rt.frame(FRAME_S);
    assert!(shown(&rt, &item(1)));
    assert!(!shown(&rt, &item(2)));
    navigation::click(&mut rt, &format!("{}-button", item(1)));
    assert!(shown(&rt, &format!("{}-confirm", item(1))));
    assert!(tree(&rt).contains("Delete :party:?"));
}

#[test]
fn an_emoji_name_with_a_space_or_a_colon_keeps_its_field_open_and_says_why() {
    let mut rt = emoji_page();
    rt.update(|shell, tx| shell.settings_edit(RowId::CreateEmoji, tx));
    rt.frame(FRAME_S);
    rt.update(|shell, _tx| {
        let panel = shell.settings.as_mut().unwrap();
        let (_, edit) = panel.editing.as_mut().expect("the field is open");
        *edit = rune::TextEdit::new("two words");
    });
    rt.frame(FRAME_S);
    assert!(tree(&rt).contains("No spaces or colons"));
    rt.update(Shell::settings_text_save);
    rt.frame(FRAME_S);
    assert!(
        rt.state.settings().unwrap().editing.is_some(),
        "still open to be fixed"
    );
    assert!(
        rt.state.settings().unwrap().new_emoji.is_none(),
        "no chooser opened"
    );
}

#[test]
fn a_name_another_emoji_has_is_refused_in_its_field() {
    let mut rt = emoji_page();
    rt.update(|shell, tx| shell.settings_edit(RowId::CreateEmoji, tx));
    rt.update(|shell, _tx| {
        let panel = shell.settings.as_mut().unwrap();
        let (_, edit) = panel.editing.as_mut().expect("the field is open");
        *edit = rune::TextEdit::new("party");
    });
    rt.frame(FRAME_S);
    assert!(tree(&rt).contains("An emoji already has this name"));
    rt.update(Shell::settings_text_save);
    rt.frame(FRAME_S);
    assert!(rt.state.settings().unwrap().editing.is_some());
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
fn a_picture_that_cannot_be_used_says_so_and_keeps_the_name_for_try_again() {
    let mut rt = emoji_page();
    rt.update(|shell, _tx| {
        let account = shell.tabs.shown().unwrap().key.account;
        shell.emoji_unusable_for_test(account, "wave".to_owned());
    });
    rt.frame(FRAME_S);
    let panel = rt.state.settings().unwrap();
    assert_eq!(panel.failed_row(), Some(RowId::CreateEmoji));
    assert_eq!(panel.new_emoji.as_deref(), Some("wave"));
}
