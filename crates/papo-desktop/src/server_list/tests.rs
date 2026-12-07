//! The server-list projection without an SDK client: registry and resources
//! in, rail entries out.

use papo_sdk::secret::CredentialGeneration;
use papo_sdk::{ChannelBadges, SavedServer, ServerAddress, UnixMicros, UnreadCount, Uuid};

use super::*;
use crate::badges::Badge;

fn server(address: &str) -> SavedServer {
    SavedServer {
        address: ServerAddress::parse(address).unwrap(),
        added_at: UnixMicros(0),
    }
}

fn account(server: &SavedServer, user: u128, active: bool) -> SavedAccount {
    SavedAccount {
        id: AccountId::new(server.address.id(), Uuid::from_u128(user)),
        username: format!("user{user}"),
        display_name: (user == 2).then(|| "Ana".to_owned()),
        avatar_ref: None,
        active,
        created_at: UnixMicros(0),
        credential_generation: CredentialGeneration::new(1),
    }
}

fn channel(id: u128, name: Option<&str>, kind: ChannelKind) -> ChannelRecord {
    ChannelRecord {
        id: Uuid::from_u128(id),
        name: name.map(str::to_owned),
        kind,
        position: None,
        topic: None,
        parent_id: None,
        permissions: Vec::new(),
        created_at: None,
        last_message: None,
        last_read_message: None,
        last_read_at: None,
        notification_settings: None,
    }
}

fn entry(id: u128, name: &str) -> ChannelEntry {
    ChannelEntry {
        id: Uuid::from_u128(id).to_string(),
        name: name.to_owned(),
        topic: None,
        badge: Badge::Nothing,
        notify: Some(NotifyMode::Mentions),
        call: false,
    }
}

fn call_entry(id: u128, name: &str) -> ChannelEntry {
    ChannelEntry {
        call: true,
        ..entry(id, name)
    }
}

#[test]
fn servers_keep_their_saved_order_and_fall_back_to_their_address() {
    let (lumen, mirante) = (
        server("https://lumen.example.invalid"),
        server("http://mirante.local"),
    );
    let registry = RegistrySnapshot {
        servers: vec![mirante.clone(), lumen.clone()],
        ..RegistrySnapshot::default()
    };
    let list = project(&registry, &HashMap::new(), &ServerBadgesSnapshot::default());
    let names: Vec<_> = list.servers.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["http://mirante.local", "lumen.example.invalid"]);
    assert_eq!(list.order(), [mirante.address.id(), lumen.address.id()]);
    assert!(
        list.servers
            .iter()
            .all(|s| s.account.is_none() && s.icon.is_none())
    );
}

#[test]
fn a_signed_in_server_takes_its_name_owner_icon_and_channels_from_its_resources() {
    let lumen = server("https://lumen.example.invalid");
    let ana = account(&lumen, 2, true);
    let registry = RegistrySnapshot {
        servers: vec![lumen.clone()],
        accounts: vec![account(&lumen, 1, false), ana.clone()],
        ..RegistrySnapshot::default()
    };
    let channels = channels(
        &[
            channel(1, Some("general"), ChannelKind::Text),
            channel(2, Some("hangout"), ChannelKind::Voice),
        ],
        None,
    );
    let resources = HashMap::from([(
        ana.id,
        ServerResources {
            capabilities: None,
            name: Some("Lumen".to_owned()),
            owner: Some("nadia".to_owned()),
            people: None,
            icon: Some(Arc::from(&b"png"[..])),
            channels,
            direct_badges: BTreeMap::new(),
            blocked: Vec::new(),
            own: OwnProfile::default(),
        },
    )]);
    let list = project(&registry, &resources, &ServerBadgesSnapshot::default());
    let shown = &list.servers[0];
    assert_eq!(shown.name, "Lumen");
    assert_eq!(shown.owner.as_deref(), Some("nadia"));
    assert_eq!(shown.icon.as_deref(), Some(&b"png"[..]));
    let account = shown.account.as_ref().unwrap();
    assert_eq!(account.id, ana.id, "the active account is shown");
    assert_eq!(
        (account.name.as_str(), account.username.as_str()),
        ("Ana", "user2")
    );
    assert_eq!(
        shown.channels,
        [entry(1, "general"), call_entry(2, "hangout")]
    );
}

#[test]
fn without_an_active_account_the_first_saved_one_is_shown() {
    let lumen = server("https://lumen.example.invalid");
    let first = account(&lumen, 1, false);
    let registry = RegistrySnapshot {
        servers: vec![lumen.clone()],
        accounts: vec![first.clone(), account(&lumen, 3, false)],
        ..RegistrySnapshot::default()
    };
    let list = project(&registry, &HashMap::new(), &ServerBadgesSnapshot::default());
    assert_eq!(list.servers[0].account.as_ref().unwrap().id, first.id);
}

#[test]
fn a_server_lists_every_account_saved_on_it_in_the_registry_s_order() {
    let (lumen, mirante) = (
        server("https://lumen.example.invalid"),
        server("https://mirante.example.invalid"),
    );
    let registry = RegistrySnapshot {
        servers: vec![lumen.clone(), mirante.clone()],
        accounts: vec![
            account(&lumen, 3, false),
            account(&mirante, 4, true),
            account(&lumen, 2, true),
        ],
        ..RegistrySnapshot::default()
    };
    let list = project(&registry, &HashMap::new(), &ServerBadgesSnapshot::default());
    let names: Vec<_> = list.servers[0]
        .accounts
        .iter()
        .map(|account| (account.name.as_str(), account.username.as_str()))
        .collect();
    assert_eq!(names, [("user3", "user3"), ("Ana", "user2")]);
    assert_eq!(list.servers[0].address, "lumen.example.invalid");
}

#[test]
fn channels_keep_the_server_s_order_with_calls_among_them_and_drop_what_cannot_be_a_row() {
    let shown = channels(
        &[
            channel(3, Some("random"), ChannelKind::Text),
            channel(1, Some("general"), ChannelKind::Text),
            channel(9, Some("Topics"), ChannelKind::Category),
            channel(5, None, ChannelKind::Text),
            channel(2, Some("hangout"), ChannelKind::Voice),
            channel(4, Some("news"), ChannelKind::Text),
        ],
        None,
    );
    assert_eq!(
        shown,
        [
            entry(3, "random"),
            entry(1, "general"),
            call_entry(2, "hangout"),
            entry(4, "news"),
        ]
    );
}

fn uuid(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn channel_badges(has_unread: Option<bool>, mentions: UnreadCount) -> Arc<ChannelBadges> {
    Arc::new(ChannelBadges {
        has_unread,
        mention_count: mentions,
        direct_message: false,
    })
}

#[test]
fn each_channel_takes_its_badge_by_identity_and_unknown_ones_show_nothing() {
    let snapshot = BadgesSnapshot {
        generation: papo_sdk::Generation::for_test(1),
        version: 1,
        channels_complete: false,
        channels: BTreeMap::from([
            (uuid(1), channel_badges(Some(true), UnreadCount::Exact(0))),
            (uuid(2), channel_badges(None, UnreadCount::AtLeast(3))),
            (uuid(3), channel_badges(None, UnreadCount::AtLeast(0))),
        ]),
    };
    let shown = channels(
        &[
            channel(1, Some("general"), ChannelKind::Text),
            channel(2, Some("media"), ChannelKind::Text),
            channel(3, Some("random"), ChannelKind::Text),
            channel(4, Some("new"), ChannelKind::Text),
            channel(5, Some("hangout"), ChannelKind::Voice),
        ],
        Some(&snapshot),
    );
    let badges: Vec<_> = shown.iter().map(|entry| entry.badge).collect();
    assert_eq!(badges[0], Badge::Unread);
    assert_eq!(badges[1].mentions().unwrap().shown(), "3+");
    assert_eq!(badges[2], Badge::Nothing, "unknown unread shows nothing");
    assert_eq!(badges[3], Badge::Nothing, "no badge image for it yet");
    assert_eq!(badges[4], Badge::Nothing);
}

#[test]
fn a_server_takes_the_aggregate_of_the_account_its_rows_show() {
    let lumen = server("https://lumen.example.invalid");
    // Neither account is active: the rows and the tile both follow the first.
    let (first, second) = (account(&lumen, 1, false), account(&lumen, 3, false));
    let registry = RegistrySnapshot {
        servers: vec![lumen.clone(), server("http://mirante.local")],
        accounts: vec![first.clone(), second.clone()],
        ..RegistrySnapshot::default()
    };
    let aggregate = |mentions| {
        // A DM's uncertain mention is in `all` only: the tile leaves it to
        // Direct.
        Arc::new(papo_sdk_ui::AccountBadges {
            all: papo_sdk_ui::BadgeAggregate {
                mention_count: UnreadCount::AtLeast(mentions + 1),
                has_unread: Some(true),
            },
            channels: papo_sdk_ui::BadgeAggregate {
                mention_count: UnreadCount::Exact(mentions),
                has_unread: Some(true),
            },
            dms: papo_sdk_ui::BadgeAggregate {
                mention_count: UnreadCount::AtLeast(1),
                has_unread: None,
            },
        })
    };
    let badges = ServerBadgesSnapshot {
        accounts: BTreeMap::from([(first.id, aggregate(120)), (second.id, aggregate(2))]),
        ..ServerBadgesSnapshot::default()
    };
    let list = project(&registry, &HashMap::new(), &badges);
    assert_eq!(list.servers[0].badge.mentions().unwrap().shown(), "99+");
    assert_eq!(
        list.servers[0].badge,
        Badge::of_aggregate(&papo_sdk_ui::BadgeAggregate {
            mention_count: UnreadCount::Exact(120),
            has_unread: Some(true),
        }),
        "the server's channels only, exactly"
    );
    assert_eq!(
        list.servers[1].badge,
        Badge::Nothing,
        "no aggregate: nothing claimed"
    );
}

#[test]
fn an_icon_is_read_again_only_when_the_accounts_pictures_change() {
    let account = AccountId::new(
        server("https://papo.example.invalid").address.id(),
        Uuid::nil(),
    );
    let mut icons = Icons::default();
    icons.read.insert(account);
    icons.read_ended(IconRead {
        account,
        bytes: Some(Arc::from(&b"icon"[..])),
    });
    // A read's own end wakes the watch; reading again then is what once spun.
    assert!(
        icons.read.contains(&account),
        "not read again on its own end"
    );
    assert_eq!(
        icons.held.get(&account).map(|bytes| &bytes[..]),
        Some(&b"icon"[..])
    );
    icons.changed(account);
    assert!(!icons.read.contains(&account), "read again after a change");
}

#[test]
fn a_read_finding_no_icon_lets_the_held_one_go() {
    let account = AccountId::new(
        server("https://papo.example.invalid").address.id(),
        Uuid::nil(),
    );
    let mut icons = Icons::default();
    icons.held.insert(account, Arc::from(&b"icon"[..]));
    icons.read_ended(IconRead {
        account,
        bytes: None,
    });
    assert!(
        !icons.held.contains_key(&account),
        "the server removed its icon"
    );
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "server-list watch workload"]
#[expect(
    clippy::print_stderr,
    reason = "reports the manual benchmark measurements"
)]
async fn many_accounts_one_change() {
    let pairs: Vec<_> = (0..24).map(|_| watch::channel(0_usize)).collect();
    let start = std::time::Instant::now();
    let mut tasks_started = 0;
    for tick in 1..=300 {
        let mut waiters = JoinSet::new();
        for (_, view) in &pairs {
            wait_for_change(view.clone(), &mut waiters);
            tasks_started += 1;
        }
        pairs[0].0.send_replace(tick);
        waiters.join_next().await.unwrap().unwrap();
    }
    eprintln!(
        "accounts=24 updates=300 watch_tasks={} elapsed_us={}",
        tasks_started,
        start.elapsed().as_micros()
    );
}
