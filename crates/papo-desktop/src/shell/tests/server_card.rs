//! The server card, headless (`docs/design.md` §8): the server pill grown
//! from its body, with the channels' modes, Mark all as read and Remove
//! server. The server list is posted as the SDK's watch would post it.

use rune::clipboard::memory;

use super::navigation::{click, entry, named};
use super::*;
use crate::channel_pane::SERVER_BODY_KEY;
use crate::design::COPIED_FOR_S;
use crate::menu::Entry;
use crate::server_card::{
    ALL_CHANNELS_KEY, COPY_ADDRESS_KEY, GROWN_CARD_KEY, MARK_READ_KEY, REMOVE_KEY, channel_mode_key,
};
use crate::server_list::{NotifyMode, ServerList};

/// The app with Lumen shown, its two channels in `modes`.
fn lumen(modes: [NotifyMode; 2]) -> Runtime<Shell> {
    let mut rt = app();
    let mut lumen = entry("Lumen", &["general", "media"]);
    for (channel, mode) in lumen.text_channels.iter_mut().zip(modes) {
        channel.notify = Some(mode);
    }
    rt.update(|shell, tx| {
        shell.servers_changed(
            ServerList {
                servers: vec![lumen],
                direct: crate::badges::Badge::default(),
                account_badges: std::collections::BTreeMap::new(),
            },
            tx,
        );
    });
    rt.frame(FRAME_S);
    rt
}

/// The open menu's items, as labels with their ticks.
fn menu_items(rt: &Runtime<Shell>) -> Vec<(String, bool)> {
    rt.state
        .nav
        .menu
        .as_ref()
        .map(|menu| {
            menu.entries
                .iter()
                .filter_map(|entry| match entry {
                    Entry::Item(item) => Some((item.label.clone(), item.radio == Some(true))),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn the_pill_s_body_opens_the_card_with_its_rows_and_escape_closes_it() {
    let mut rt = lumen([NotifyMode::Mentions, NotifyMode::Mentions]);
    click(&mut rt, SERVER_BODY_KEY);
    assert!(rt.find(GROWN_CARD_KEY).is_some(), "{}", tree(&rt));
    for key in [
        COPY_ADDRESS_KEY.to_owned(),
        channel_mode_key("Lumen-general"),
        channel_mode_key("Lumen-media"),
        ALL_CHANNELS_KEY.to_owned(),
        MARK_READ_KEY.to_owned(),
        REMOVE_KEY.to_owned(),
    ] {
        assert!(rt.find(&key).is_some(), "{key} missing: {}", tree(&rt));
    }
    let tree = tree(&rt);
    assert!(tree.contains("\"general, Mentions only\""), "{tree}");
    assert!(tree.contains("All channels, Mentions only"), "{tree}");
    assert!(tree.contains("Mark all as read"), "{tree}");
    press(&mut rt, Key::Escape);
    assert!(rt.find(GROWN_CARD_KEY).is_none());
}

#[test]
fn a_channel_s_row_opens_the_three_modes_beside_it_with_the_card_kept() {
    let mut rt = lumen([NotifyMode::All, NotifyMode::Mentions]);
    click(&mut rt, SERVER_BODY_KEY);
    click(&mut rt, &channel_mode_key("Lumen-general"));
    assert_eq!(
        menu_items(&rt),
        vec![
            ("All messages".to_owned(), true),
            ("Mentions only".to_owned(), false),
            ("Off".to_owned(), false),
        ]
    );
    assert!(
        rt.find(GROWN_CARD_KEY).is_some(),
        "the card stays under its menu"
    );
}

#[test]
fn all_channels_reads_a_dash_while_the_channels_differ_and_ticks_nothing() {
    let mut rt = lumen([NotifyMode::All, NotifyMode::Off]);
    click(&mut rt, SERVER_BODY_KEY);
    assert!(tree(&rt).contains("All channels, —"), "{}", tree(&rt));
    click(&mut rt, ALL_CHANNELS_KEY);
    assert!(menu_items(&rt).iter().all(|(_, ticked)| !ticked));
}

#[test]
fn copy_address_copies_the_whole_address_and_reads_copied_for_a_moment() {
    let mut rt = lumen([NotifyMode::Mentions, NotifyMode::Mentions]);
    let clipboard = memory();
    rt.use_clipboard(&clipboard);
    // The window's poll, which ends "Copied".
    rt.poll = Some(Shell::poll);
    click(&mut rt, SERVER_BODY_KEY);
    click(&mut rt, COPY_ADDRESS_KEY);
    assert_eq!(
        clipboard.text().map(|text| text.to_string()).as_deref(),
        Some("https://Lumen.example.invalid")
    );
    assert!(
        tree(&rt).contains("\"Copied, Lumen.example.invalid\""),
        "{}",
        tree(&rt)
    );
    rt.frame(COPIED_FOR_S);
    rt.frame(FRAME_S);
    assert!(
        tree(&rt).contains("\"Copy address, Lumen.example.invalid\""),
        "{}",
        tree(&rt)
    );
}

#[test]
fn remove_server_on_the_card_asks_the_same_question() {
    let mut rt = lumen([NotifyMode::Mentions, NotifyMode::Mentions]);
    click(&mut rt, SERVER_BODY_KEY);
    click(&mut rt, REMOVE_KEY);
    assert!(rt.find(GROWN_CARD_KEY).is_none(), "the card gives way");
    assert!(tree(&rt).contains("Remove Lumen?"), "{}", tree(&rt));
    assert_eq!(rt.state.nav.removing, Some(named("Lumen")));
}

#[test]
fn an_open_card_asks_for_no_more_frames() {
    let mut rt = lumen([NotifyMode::Mentions, NotifyMode::Mentions]);
    click(&mut rt, SERVER_BODY_KEY);
    assert!(settles(&mut rt), "an idle card draws nothing");
}

#[test]
fn escape_with_a_mode_menu_open_closes_the_menu_and_keeps_the_card() {
    let mut rt = lumen([NotifyMode::Mentions, NotifyMode::Mentions]);
    click(&mut rt, SERVER_BODY_KEY);
    click(&mut rt, ALL_CHANNELS_KEY);
    assert!(rt.state.nav.menu.is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.state.nav.menu.is_none());
    assert!(rt.find(GROWN_CARD_KEY).is_some(), "{}", tree(&rt));
    press(&mut rt, Key::Escape);
    assert!(rt.find(GROWN_CARD_KEY).is_none());
}

#[test]
fn going_to_direct_closes_the_card_for_good() {
    let mut rt = lumen([NotifyMode::Mentions, NotifyMode::Mentions]);
    click(&mut rt, SERVER_BODY_KEY);
    rt.update(Shell::select_direct);
    rt.frame(FRAME_S);
    rt.update(|shell, tx| shell.select_server(named("Lumen"), tx));
    rt.frame(FRAME_S);
    assert!(rt.find(GROWN_CARD_KEY).is_none(), "{}", tree(&rt));
}
