//! Settings › Notifications (`docs/design.md` §8): the account's four
//! switches as the server confirmed them (and none guessed before), the line
//! that says they follow the account, and Channel notifications opening the
//! server card.

use rune::Runtime;

use super::navigation::{ana, click, entry, named};
use super::settings::open;
use super::*;
use crate::badges::Badge;
use crate::live_watch::Posted;
use crate::server_card::GROWN_CARD_KEY;
use crate::server_list::ServerList;
use crate::settings::{PageId, RowId};

/// The app with Lumen's account signed in and Settings › Notifications
/// open.
fn notifications_page() -> Runtime<Shell> {
    let mut rt = app();
    let lumen = entry("Lumen", &["general"]);
    rt.update(move |shell, tx| {
        shell.servers_changed(
            ServerList {
                servers: vec![lumen],
                direct: Badge::default(),
                account_badges: std::collections::BTreeMap::new(),
            },
            tx,
        );
        shell.nav.select_server(named("Lumen"));
    });
    rt.frame(FRAME_S);
    open(&mut rt);
    click(
        &mut rt,
        &format!("settings-nav-{:?}", PageId::Notifications),
    );
    rt
}

fn confirm(rt: &mut Runtime<Shell>, switches: Option<papo_sdk::AccountNotifications>) {
    rt.update(move |shell, tx| {
        shell.activity_posted(ana("Lumen").id, Posted::Notifications(switches), tx);
    });
    rt.frame(FRAME_S);
}

#[test]
fn before_the_server_confirms_them_the_switches_say_not_connected() {
    let rt = notifications_page();
    let tree = tree(&rt);
    assert!(tree.contains("Message notifications"), "{tree}");
    assert!(tree.contains("Not connected"), "{tree}");
    let json = rt.accessibility_json();
    for row in [
        RowId::MessageNotifications,
        RowId::NotifyMentions,
        RowId::ShowMessage,
        RowId::NotificationSound,
    ] {
        assert_eq!(
            checked(&json, &row.key()),
            None,
            "{row:?} is no switch until the server confirms its value"
        );
    }
    assert!(
        tree.contains("These follow your account on Lumen."),
        "{tree}"
    );
}

#[test]
fn the_switches_show_what_the_server_confirmed() {
    let mut rt = notifications_page();
    confirm(
        &mut rt,
        Some(papo_sdk::AccountNotifications {
            enabled: true,
            mentions: true,
            message_preview: false,
            sound: true,
        }),
    );
    let tree = rt.accessibility_json();
    assert_eq!(
        checked(&tree, &RowId::MessageNotifications.key()),
        Some(true)
    );
    assert_eq!(checked(&tree, &RowId::ShowMessage.key()), Some(false));
}

/// Whether the switch keyed `key` reads as checked in the accessibility
/// tree; none when no such node, or it is no switch.
fn checked(node: &serde_json::Value, key: &str) -> Option<bool> {
    if node["key"] == key {
        if node["role"] != "switch" {
            return None;
        }
        let states = node["states"].as_array();
        return Some(states.is_some_and(|states| states.iter().any(|state| state == "checked")));
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| checked(child, key))
}

#[test]
fn channel_notifications_closes_the_panel_and_opens_the_server_card() {
    let mut rt = notifications_page();
    click(&mut rt, &RowId::ChannelNotifications.key());
    assert!(rt.state.settings().is_none());
    assert!(rt.find(GROWN_CARD_KEY).is_some(), "{}", tree(&rt));
}
