//! The last place, headless: the SDK's remembered place is handed to the
//! shell as its read would, and what would be remembered is read back.

use papo_sdk::{LastChannel, LastConversation, LastPlace, RememberedPlace};

use super::navigation::{ana, named, with_servers};
use super::*;
use crate::shell::last_place::Record;

fn channel(index: u128) -> Uuid {
    Uuid::from_u128(index)
}

fn remembered(place: Option<LastPlace>, channels: Vec<LastChannel>) -> RememberedPlace {
    let mut remembered = RememberedPlace::default();
    remembered.place = place;
    remembered.channels = channels;
    remembered
}

#[test]
fn a_relaunch_opens_the_last_server_at_its_channel_and_every_server_keeps_its_own() {
    let mut rt = with_servers();
    let (lumen, mirante) = (named("Lumen"), named("Mirante"));
    let read = remembered(
        Some(LastPlace::Server(mirante)),
        vec![
            LastChannel::new(ana("Lumen").id, channel(1)),
            LastChannel::new(ana("Mirante").id, channel(2)),
        ],
    );
    assert_eq!(
        rt.state.place_to_remember(),
        None,
        "nothing before the restore"
    );
    rt.update(move |shell, tx| shell.place_read(read, tx));
    let nav = &rt.state.nav;
    assert_eq!(nav.selected().map(|server| server.id), Some(mirante));
    assert_eq!(
        nav.picked_channel(mirante),
        Some(channel(2).to_string().as_str())
    );
    assert_eq!(
        nav.picked_channel(lumen),
        Some(channel(1).to_string().as_str())
    );
    assert_eq!(
        rt.state.place_to_remember(),
        Some(Record::Channel(ana("Mirante").id, channel(2)))
    );
}

#[test]
fn a_place_chosen_before_the_restore_wins_over_it() {
    let mut rt = with_servers();
    let lumen = named("Lumen");
    rt.update(move |shell, tx| shell.select_server(lumen, tx));
    let read = remembered(
        Some(LastPlace::Server(named("Mirante"))),
        vec![LastChannel::new(ana("Mirante").id, channel(2))],
    );
    rt.update(move |shell, tx| shell.place_read(read, tx));
    let nav = &rt.state.nav;
    assert_eq!(nav.selected().map(|server| server.id), Some(lumen));
    assert_eq!(
        nav.picked_channel(named("Mirante")),
        Some(channel(2).to_string().as_str()),
        "the other server still keeps its channel"
    );
    assert_eq!(
        rt.state.place_to_remember(),
        Some(Record::Place(LastPlace::Server(lumen))),
        "a server's first channel, only fallen back to, is not remembered"
    );
}

#[test]
fn direct_reopens_and_waits_for_its_conversation() {
    let mut rt = with_servers();
    let conversation = LastConversation::new(ana("Lumen").id, channel(9));
    let read = remembered(
        Some(LastPlace::Direct {
            conversation: Some(conversation),
        }),
        Vec::new(),
    );
    rt.update(move |shell, tx| shell.place_read(read, tx));
    assert!(rt.state.nav.direct_shown());
    assert!(
        rt.state.nav.picked_dm().is_none(),
        "picked once the list holds it"
    );
}

/// The rail's servers posted again, as the SDK's watch does on any change
/// (a badge, an unread count), Lumen showing `lumen_account`.
fn post_servers(rt: &mut Runtime<Shell>, lumen_account: crate::server_list::AccountEntry) {
    use super::navigation::entry;
    let mut lumen = entry("Lumen", &["general", "media"]);
    lumen.account = Some(lumen_account.clone());
    lumen.accounts = vec![ana("Lumen"), lumen_account];
    rt.update(move |shell, tx| {
        shell.servers_changed(
            crate::server_list::ServerList {
                servers: vec![lumen, entry("Mirante", &["avisos"])],
                direct: crate::badges::Badge::default(),
                account_badges: std::collections::BTreeMap::new(),
            },
            tx,
        );
    });
}

#[test]
fn places_shown_after_the_restore_are_remembered_across_later_server_updates() {
    let mut rt = with_servers();
    rt.update(|shell, tx| shell.place_read(RememberedPlace::default(), tx));
    post_servers(&mut rt, ana("Lumen"));
    let mirante = named("Mirante");
    rt.update(move |shell, tx| shell.select_server(mirante, tx));
    post_servers(&mut rt, ana("Lumen"));
    assert_eq!(
        rt.state.place_to_remember(),
        Some(Record::Place(LastPlace::Server(mirante)))
    );
}

#[test]
fn an_awaited_conversation_counts_as_the_place_until_the_person_goes_elsewhere() {
    let mut rt = with_servers();
    let conversation = LastConversation::new(ana("Lumen").id, channel(9));
    let read = remembered(
        Some(LastPlace::Direct {
            conversation: Some(conversation),
        }),
        Vec::new(),
    );
    rt.update(move |shell, tx| shell.place_read(read, tx));
    assert_eq!(
        rt.state.place_to_remember(),
        Some(Record::Place(LastPlace::Direct {
            conversation: Some(conversation)
        })),
        "not Direct's list, while the conversation's row is on its way"
    );
    let lumen = named("Lumen");
    rt.update(move |shell, tx| shell.select_server(lumen, tx));
    // Headless, `sync_timeline` records nothing (no SDK): record each step
    // as it would.
    assert_eq!(
        rt.state.place_to_remember(),
        Some(Record::Place(LastPlace::Server(lumen)))
    );
    rt.update(|shell, _tx| shell.nav.select_direct());
    assert_eq!(
        rt.state.place_to_remember(),
        Some(Record::Place(LastPlace::Direct { conversation: None })),
        "left once, it is no longer awaited"
    );
}

#[test]
fn a_failed_read_remembers_nothing_until_a_place_is_picked() {
    let mut rt = with_servers();
    rt.update(|shell, _tx| shell.place_unread());
    assert_eq!(
        rt.state.place_to_remember(),
        None,
        "the stored place may be good"
    );
    let mirante = named("Mirante");
    rt.update(move |shell, tx| shell.select_server(mirante, tx));
    assert_eq!(
        rt.state.place_to_remember(),
        Some(Record::Place(LastPlace::Server(mirante)))
    );
}

#[test]
fn a_server_that_switches_accounts_opens_the_new_accounts_channel() {
    let mut rt = with_servers();
    let lumen = named("Lumen");
    let bea = crate::server_list::AccountEntry {
        id: AccountId::new(lumen, Uuid::from_u128(77)),
        name: "Bea".to_owned(),
        username: "bea".to_owned(),
    };
    let read = remembered(
        Some(LastPlace::Server(lumen)),
        vec![
            LastChannel::new(ana("Lumen").id, channel(1)),
            LastChannel::new(bea.id, channel(2)),
        ],
    );
    rt.update(move |shell, tx| shell.place_read(read, tx));
    assert_eq!(
        rt.state.nav.picked_channel(lumen),
        Some(channel(1).to_string().as_str())
    );
    post_servers(&mut rt, bea.clone());
    assert_eq!(
        rt.state.nav.picked_channel(lumen),
        Some(channel(2).to_string().as_str())
    );
    assert_eq!(
        rt.state.place_to_remember(),
        Some(Record::Channel(bea.id, channel(2)))
    );
}
