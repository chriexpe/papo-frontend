//! Server settings, headless: opened from the server pill's ⚙ while the account may use a page,
//! their pages following its capabilities, and a channel's Access as the backend has it.

use std::sync::Arc;

use papo_sdk::{Channel, Generation, ResourceSnapshot, UserSummary};

use super::navigation::click;
use super::replying::{conversation, resources_owned_by};
use super::*;
use crate::channel_pane::SERVER_OPTIONS_KEY;
use crate::settings::{PageId, RowId, Scope};
use crate::timeline::TimelineKey;

fn shown(rt: &Runtime<Shell>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

/// A channel of Lumen, which the account owns (`owner` true) or only joined.
pub(super) fn publish_resources(shell: &mut Shell, resources: ResourceSnapshot, tx: &mut rune::Tx) {
    let open = shell.tabs.shown_mut().unwrap();
    let account = open.key.account;
    let caps = papo_sdk_ui::ServerCapabilities::for_account(&resources, account.user()).ok();
    open.resources = Some(Arc::new(resources));
    let mut rail = shell.nav.servers().clone();
    rail.servers
        .iter_mut()
        .find(|server| server.id == account.server())
        .unwrap()
        .capabilities = caps;
    shell.servers_changed(rail, tx);
}

fn lumen(owner: bool) -> Runtime<Shell> {
    let mut rt = conversation("");
    rt.update(move |shell, tx| {
        let open = shell.tabs.shown().unwrap();
        let me = open.key.account.user();
        let owner = if owner { me } else { Uuid::from_u128(0x4001) };
        publish_resources(shell, resources_owned_by(open.key, owner), tx);
    });
    rt.frame(FRAME_S);
    rt
}

#[test]
fn the_gear_shows_only_for_an_account_that_may_use_a_page() {
    assert!(!shown(&lumen(false), SERVER_OPTIONS_KEY), "a member: no ⚙");
    assert!(shown(&lumen(true), SERVER_OPTIONS_KEY), "the owner: ⚙");
}

#[test]
fn an_owner_can_open_settings_without_a_channel() {
    let mut rail = lumen(true).state.nav.servers().clone();
    for server in &mut rail.servers {
        server.channels.clear();
    }
    let server = rail.servers[0].id;
    let mut rt = app();
    rt.update(move |shell, tx| {
        shell.servers_changed(rail, tx);
        shell.nav.select_server(server);
    });
    rt.frame(FRAME_S);
    assert!(rt.state.tabs.shown().is_none());
    click(&mut rt, SERVER_OPTIONS_KEY);
    assert!(rt.state.settings().is_some());
}

#[test]
fn the_gear_opens_server_settings_on_overview_with_their_pages() {
    let mut rt = lumen(true);
    click(&mut rt, SERVER_OPTIONS_KEY);
    let panel = rt.state.settings().expect("the panel");
    assert!(matches!(panel.scope(), Scope::Server(_)));
    assert_eq!(panel.page(), PageId::ServerOverview);
    assert!(shown(&rt, &RowId::ServerName.key()));
    assert!(shown(&rt, "settings-nav-ServerChannels"));
    let tree = tree(&rt);
    assert!(tree.contains("Server settings"), "the dialog's name");
    click(&mut rt, "settings-nav-ServerChannels");
    assert!(shown(&rt, &RowId::CreateChannel.key()));
    // ⚙ again closes them.
    rt.update(Shell::toggle_server_settings);
    rt.frame(FRAME_S);
    assert!(rt.state.settings().is_none());
}

#[test]
fn an_open_channel_says_so_and_offers_to_limit_it() {
    let mut rt = lumen(true);
    click(&mut rt, SERVER_OPTIONS_KEY);
    let channel = rt.state.tabs.shown().unwrap().key.channel;
    rt.update(move |shell, tx| shell.settings_page(PageId::ServerChannel(channel), tx));
    rt.frame(FRAME_S);
    let tree = tree(&rt);
    assert!(tree.contains("Everyone can read, write and join"), "{tree}");
    assert!(shown(&rt, &RowId::ChannelName(channel).key()));
    assert!(shown(&rt, &RowId::ChannelTopic(channel).key()));
    assert!(shown(&rt, &RowId::DeleteChannel(channel).key()));
    // No role to list: no Limit to roles.
    assert!(!shown(&rt, &RowId::ChannelAddRole(channel).key()));
}

#[test]
fn losing_the_permission_closes_server_settings() {
    let mut rt = lumen(true);
    click(&mut rt, SERVER_OPTIONS_KEY);
    assert!(rt.state.settings().is_some());
    // The account's resources now say someone else owns the server.
    rt.update(|shell, tx| {
        let open = shell.tabs.shown().unwrap();
        let (key, account) = (open.key, open.key.account);
        let resources = Arc::new(resources_owned_by(key, Uuid::from_u128(0x4001)));
        let ticket = shell.server_admin_ticket().unwrap();
        publish_resources(shell, (*resources).clone(), tx);
        shell.server_admin_posted_for_test(account, ticket, resources);
    });
    rt.frame(FRAME_S);
    assert!(
        rt.state.settings().is_none(),
        "no page left: the panel goes"
    );
    assert!(!shown(&rt, SERVER_OPTIONS_KEY));
}

#[test]
fn an_answer_lands_only_on_the_panel_it_was_sent_from() {
    let mut rt = lumen(true);
    click(&mut rt, SERVER_OPTIONS_KEY);
    let first = rt.state.settings().unwrap().serial();
    // The same server's settings closed and opened again meanwhile.
    rt.update(Shell::toggle_server_settings);
    rt.update(Shell::toggle_server_settings);
    rt.update(move |shell, _tx| {
        assert_ne!(shell.settings().unwrap().serial(), first);
        assert!(!shell.server_failed_for_test(
            first,
            RowId::ServerName,
            crate::settings::ServerTarget::Name("Lumen 2".into()),
        ));
        assert!(shell.settings().unwrap().failed_row().is_none());
        // Its own panel's answer lands.
        let now = shell.settings().unwrap().serial();
        assert!(shell.server_failed_for_test(
            now,
            RowId::ServerName,
            crate::settings::ServerTarget::Name("Lumen 2".into()),
        ));
        assert_eq!(
            shell.settings().unwrap().failed_row(),
            Some(RowId::ServerName)
        );
    });
}

#[test]
fn escape_gives_the_keyboard_back_to_the_servers_gear() {
    let mut rt = lumen(true);
    click(&mut rt, SERVER_OPTIONS_KEY);
    press(&mut rt, Key::Escape);
    assert!(rt.state.settings().is_none());
    let focused = rt
        .elements()
        .into_iter()
        .find(|element| element.focused)
        .and_then(|element| element.key);
    assert_eq!(focused.as_deref(), Some(SERVER_OPTIONS_KEY));
}

/// The account's own server with `general` and `random` at these positions.
fn two_channels(key: TimelineKey, general_at: i64, random_at: i64) -> ResourceSnapshot {
    let server = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(0x4000).to_string(),
        "name": "Lumen",
        "owner_id": key.account.user().to_string(),
    }))
    .unwrap();
    let channel = |id: Uuid, name: &str, position: i64| Channel {
        id: Some(id.to_string()),
        name: Some(name.to_owned()),
        r#type: Some("text".to_owned()),
        position: Some(position),
        permissions: Some(Vec::new()),
        ..Channel::default()
    };
    let me = UserSummary {
        id: Some(key.account.user().to_string()),
        username: Some("me".to_owned()),
        roles: Some(Vec::new()),
        ..UserSummary::default()
    };
    ResourceSnapshot::fixture(
        Generation::for_test(1),
        Some(server),
        // In the order of their positions, as the SDK holds them.
        if general_at < random_at {
            vec![
                channel(key.channel, "general", general_at),
                channel(random(), "random", random_at),
            ]
        } else {
            vec![
                channel(random(), "random", random_at),
                channel(key.channel, "general", general_at),
            ]
        },
        Vec::new(),
        vec![me],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        key.account.user(),
    )
    .unwrap()
}

fn random() -> Uuid {
    Uuid::from_u128(0x4100)
}

fn tile_of(rt: &Runtime<Shell>, channel: Uuid) -> ([f32; 4], [f32; 4]) {
    let key = format!("{}-tile", RowId::ServerChannel(channel).key());
    let tile = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key.as_str()))
        .expect("the channel's tile");
    (tile.rect, tile.target)
}

#[test]
fn a_channel_that_moves_slides_to_its_new_place() {
    let mut rt = lumen(true);
    let key = rt.state.tabs.shown().unwrap().key;
    rt.update(move |shell, _tx| {
        shell.tabs.shown_mut().unwrap().resources = Some(Arc::new(two_channels(key, 1, 2)));
    });
    click(&mut rt, SERVER_OPTIONS_KEY);
    click(&mut rt, "settings-nav-ServerChannels");
    rt.frame(2.0);
    let (before, _) = tile_of(&rt, random());
    // The SDK publishes random above general, as the watch posts it.
    rt.update(move |shell, tx| {
        let ticket = shell.server_admin_ticket().unwrap();
        let moved = Arc::new(two_channels(key, 2, 1));
        assert!(shell.server_admin_posted_for_test(key.account, ticket, moved));
        tx.animated();
    });
    rt.frame(FRAME_S);
    let (drawn, target) = tile_of(&rt, random());
    assert!(target[1] < before[1], "random's place is now above");
    assert!(
        drawn[1] > target[1] + 1.0 && drawn[1] <= before[1],
        "a frame in, it is on its way: drawn {drawn:?}, place {target:?}"
    );
    rt.frame(2.0);
    let (drawn, target) = tile_of(&rt, random());
    assert!((drawn[1] - target[1]).abs() < 0.5, "it lands");
}

#[test]
fn closing_server_settings_fades_the_panel_where_it_was() {
    let mut rt = lumen(true);
    click(&mut rt, SERVER_OPTIONS_KEY);
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    let panel = |rt: &Runtime<Shell>| {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(crate::settings::SETTINGS_KEY))
            .map(|element| (element.rect, element.exiting))
    };
    let (open, _) = panel(&rt).expect("server settings are open");
    press(&mut rt, Key::Escape);
    // Its holder takes Settings' pins at once; the leaving panel stays put as it fades.
    let mut exiting_frames = 0;
    while let Some((rect, exiting)) = panel(&rt) {
        assert!(exiting, "it is leaving");
        assert_eq!(rect, open, "it fades where it was");
        exiting_frames += 1;
        assert!(exiting_frames < 60, "it goes");
        rt.frame(FRAME_S);
    }
    assert!(exiting_frames > 1, "it fades rather than going at once");
}
