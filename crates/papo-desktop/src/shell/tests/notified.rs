//! A click on a notification (`docs/design.md` §8), headless: its channel
//! opens on its server, and on an account its server does not show it
//! waits for the switch to publish, then opens.

use rune::Runtime;

use super::navigation::{ana, entry, named};
use super::*;
use crate::badges::Badge;
use crate::notifier::Notified;
use crate::server_list::{AccountEntry, ServerList};

const GENERAL: Uuid = Uuid::from_u128(0x5100);
const MEDIA: Uuid = Uuid::from_u128(0x5101);

fn bia() -> AccountEntry {
    AccountEntry {
        id: AccountId::new(named("Lumen"), Uuid::from_u128(2)),
        name: "Bia".to_owned(),
        username: "bia".to_owned(),
    }
}

/// Lumen, with `shown` as its shown account and Ana and Bia saved there.
fn lumen(shown: AccountEntry) -> ServerList {
    let mut lumen = entry("Lumen", &["general", "media"]);
    lumen.channels[0].id = GENERAL.to_string();
    lumen.channels[1].id = MEDIA.to_string();
    lumen.account = Some(shown);
    lumen.accounts = vec![ana("Lumen"), bia()];
    ServerList {
        servers: vec![lumen, entry("Mirante", &["avisos"])],
        direct: Badge::default(),
        account_badges: std::collections::BTreeMap::new(),
    }
}

fn app_on(list: ServerList) -> Runtime<Shell> {
    let mut rt = app();
    rt.update(move |shell, tx| {
        shell.servers_changed(list, tx);
        shell.nav.select_server(named("Mirante"));
    });
    rt.frame(FRAME_S);
    rt
}

fn notified(account: AccountId, channel: Uuid) -> Notified {
    Notified {
        target: papo_sdk::NotificationTarget {
            account,
            generation: papo_sdk::Generation::for_test(1),
            channel,
            message: Uuid::from_u128(0x5200),
        },
        at: None,
        direct: false,
    }
}

#[test]
fn a_click_opens_its_channel_on_its_server() {
    let mut rt = app_on(lumen(ana("Lumen")));
    let target = notified(ana("Lumen").id, MEDIA);
    rt.update(move |shell, tx| {
        assert!(shell.open_notified(target, tx));
    });
    assert_eq!(
        rt.state.nav.selected().map(|server| server.id),
        Some(named("Lumen"))
    );
    let media = MEDIA.to_string();
    assert_eq!(rt.state.nav.selected_channel(), Some(media.as_str()));
}

#[test]
fn a_click_for_another_account_waits_for_the_switch_then_opens() {
    let mut rt = app_on(lumen(ana("Lumen")));
    let target = notified(bia().id, MEDIA);
    rt.update(move |shell, tx| {
        assert!(!shell.open_notified(target, tx), "it waits for Bia to show");
    });
    assert_eq!(
        rt.state.nav.selected().map(|server| server.id),
        Some(named("Mirante"))
    );
    rt.update(|shell, tx| {
        shell.servers_changed(lumen(bia()), tx);
    });
    let media = MEDIA.to_string();
    assert_eq!(
        rt.state.nav.selected().map(|server| server.id),
        Some(named("Lumen"))
    );
    assert_eq!(rt.state.nav.selected_channel(), Some(media.as_str()));
}

#[test]
fn a_direct_click_waits_for_its_rows_after_the_rail_switches() {
    let mut rt = app_on(lumen(ana("Lumen")));
    let mut target = notified(bia().id, MEDIA);
    target.direct = true;
    rt.update(move |shell, tx| {
        assert!(!shell.open_notified(target, tx));
        shell.servers_changed(lumen(bia()), tx);
        assert!(shell.waiting_notified.is_some());
        let mut row = (*direct::dm(MEDIA.as_u128(), Uuid::from_u128(5), "Lia", "Lumen")).clone();
        row.id.account = bia().id;
        shell.direct_posted([std::sync::Arc::new(row)].into_iter().collect(), tx);
    });
    assert_eq!(rt.state.nav.picked_dm().unwrap().id.account, bia().id);
    assert_eq!(rt.state.nav.picked_dm().unwrap().id.channel, MEDIA);
    assert!(rt.state.waiting_notified.is_none());
}

#[test]
fn a_waiting_click_is_dropped_when_the_person_goes_somewhere() {
    let mut rt = app_on(lumen(ana("Lumen")));
    let target = notified(bia().id, MEDIA);
    rt.update(move |shell, tx| {
        shell.open_notified(target, tx);
        shell.select_server(named("Mirante"), tx);
        shell.servers_changed(lumen(bia()), tx);
    });
    assert_eq!(
        rt.state.nav.selected().map(|server| server.id),
        Some(named("Mirante")),
        "Bia showing later opens nothing"
    );
}

#[test]
fn a_click_preserves_the_open_attachment_edit_until_the_person_settles_it() {
    use rune::{Key, Mods};

    let mut rt = tray::with_three();
    rt.poll = Some(Shell::poll);
    tray::shift_tab(&mut rt);
    tray::key_with(&mut rt, Key::Enter, Mods::default());
    rt.update(|shell, tx| {
        let original = composer::shown(shell);
        shell
            .editor
            .as_mut()
            .unwrap()
            .editor
            .name
            .replace_text("unfinished");
        let target = notified(original.account, Uuid::from_u128(2));
        assert!(!shell.open_notified(target, tx));
        assert_eq!(composer::shown(shell), original);
        assert!(shell.editor.is_some());
    });
    tray::key_with(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.editor.is_none());
    assert_eq!(composer::shown(&rt.state).channel, Uuid::from_u128(2));
    assert!(rt.state.waiting_notified.is_none());
}

mod selection;
