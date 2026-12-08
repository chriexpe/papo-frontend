//! People's photos on their avatars, headless: a message row's letter gives way to its
//! author's photo once the photo is read.

use super::composer::shown as shown_key;
use super::replying::{conversation, lia, message_id};
use super::*;
use crate::timeline::rows::message_key;

/// What message `n`'s avatar draws as text: its letter, while it has no photo.
fn avatar_text(rt: &Runtime<Shell>, n: u128) -> Vec<String> {
    let row = message_key(message_id(n));
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting && element.path.contains(&row))
        .filter(|element| element.path.contains("avatar"))
        .filter_map(|element| element.text)
        .collect()
}

#[test]
fn a_message_rows_letter_gives_way_to_its_authors_photo_once_read() {
    let mut rt = conversation("");
    assert_eq!(avatar_text(&rt, 1), ["L"], "the letter before the photo");
    rt.update(|shell, _tx| {
        let account = shown_key(shell).account;
        let images = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let avatar = images.rgba(2, 2, vec![255; 16]);
        shell.pictures.read_for_test(
            account,
            lia(),
            crate::shell::Pictures {
                avatar: Some(avatar),
                banner: None,
            },
        );
    });
    rt.frame(FRAME_S);
    assert!(avatar_text(&rt, 1).is_empty(), "the photo, not the letter");
}

#[test]
fn switching_accounts_preserves_reveals_and_removing_an_inactive_account_retires_its_pictures() {
    let mut rt = navigation::with_servers();
    rt.update(|shell, tx| {
        let mut list = shell.nav.servers().clone();
        let previous = list.servers[0].accounts[0].clone();
        let mut other = previous.clone();
        other.id = AccountId::new(previous.id.server(), Uuid::from_u128(23));
        let revealed = crate::media_store::MediaKey::attachment(previous.id, Uuid::nil());
        std::sync::Arc::make_mut(&mut shell.revealed).insert(revealed);
        shell
            .pictures
            .read_for_test(previous.id, lia(), crate::shell::Pictures::default());
        shell
            .pictures
            .read_for_test(other.id, lia(), crate::shell::Pictures::default());
        list.servers[0].accounts.push(other.clone());
        list.servers[0].account = Some(other.clone());
        shell.servers_changed(list.clone(), tx);
        assert!(shell.revealed.contains(&revealed));
        assert!(shell.pictures.get(previous.id, lia()).is_some());
        list.servers[0]
            .accounts
            .retain(|entry| entry.id != previous.id);
        shell.servers_changed(list, tx);
        assert!(!shell.revealed.contains(&revealed));
        assert!(shell.pictures.get(previous.id, lia()).is_none());
        assert!(shell.pictures.get(other.id, lia()).is_some());
    });
}
