//! People's photos on their avatars, headless: a message row's letter gives way to its
//! author's photo once the photo is read.

use super::composer::shown as shown_key;
use super::replying::{conversation, lia, message_id};
use super::*;
use crate::avatar_photos::AvatarPhoto;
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
        let pixels = rune::Pixels::new();
        pixels.set(2, 2, vec![255; 16]);
        shell
            .avatar_reads
            .read_for_test(account, lia(), AvatarPhoto::new(pixels));
    });
    rt.frame(FRAME_S);
    assert!(avatar_text(&rt, 1).is_empty(), "the photo, not the letter");
}
