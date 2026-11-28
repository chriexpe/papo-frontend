//! The live server list: the rail's servers in their saved order, each with
//! its name, icon and channels and the account signed in to it.
//!
//! Owns the projection from the SDK's registry and each account session's
//! resources ([`project`]) and the watch that posts it whenever it changes.
//! The SDK owns the registry, sessions and resources; this keeps only what
//! the rail and the channel list draw, badges included: each channel's from
//! its account's badge image, each server's from the SDK's aggregate for the
//! same account.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use futures_util::StreamExt;
use papo_sdk::{
    AccountId, BackendMode, BadgesSnapshot, ChannelKind, ChannelRecord, ClientHandle,
    MAX_ICON_BYTES, MediaSource, RegistrySnapshot, ResourceSnapshot, SavedAccount, ServerId,
    Session, Uuid,
};
use papo_sdk_ui::{ServerBadgesSnapshot, ServerListService};
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::badges::Badge;
use crate::own_profile::OwnProfile;
use crate::sdk_bridge::Updates;
use crate::sign_in::shown_address;

/// The rail's servers, in the order the person saved them.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct ServerList {
    pub(crate) servers: Vec<ServerEntry>,
    /// The direct conversations' badge: each server's shown account's, as
    /// one (`ServerBadgesSnapshot::direct_messages`).
    pub(crate) direct: Badge,
    /// Every saved account's badge, its channels and DMs together, shown
    /// or not: the SDK keeps each account's session live. An account with
    /// no open session has none.
    pub(crate) account_badges: BTreeMap<AccountId, Badge>,
}

impl ServerList {
    pub(crate) fn get(&self, id: ServerId) -> Option<&ServerEntry> {
        self.servers.iter().find(|server| server.id == id)
    }

    pub(crate) fn order(&self) -> Vec<ServerId> {
        self.servers.iter().map(|server| server.id).collect()
    }
}

impl std::fmt::Debug for ServerList {
    /// Names no server: the count only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerList")
            .field("servers", &self.servers.len())
            .field("direct", &self.direct)
            .field("account_badges", &self.account_badges.len())
            .finish()
    }
}

/// One server in the rail.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ServerEntry {
    pub(crate) id: ServerId,
    /// The name its resource gives once an account is signed in, else its
    /// address as shown.
    pub(crate) name: String,
    /// Its address as shown: without `https://` or a trailing slash.
    pub(crate) address: String,
    /// Its address as saved, scheme included: what Copy address copies.
    pub(crate) url: String,
    /// Its address's host, lowercase: a link to it opens without asking.
    pub(crate) host: Option<String>,
    /// Its owner's username, when the resource names one.
    pub(crate) owner: Option<String>,
    /// How many people the server says it has, once its resources are read.
    pub(crate) people: Option<u64>,
    /// Its icon's encoded bytes from the account's media store, at most
    /// `MAX_ICON_BYTES`; not decoded here.
    pub(crate) icon: Option<Arc<[u8]>>,
    /// The account the channel list shows: the active one, else the first.
    pub(crate) account: Option<AccountEntry>,
    /// Every account saved on it, in the registry's order: the accounts a
    /// switch can pick from.
    pub(crate) accounts: Vec<AccountEntry>,
    /// Text channels in the server's order; channels of unknown kinds too.
    pub(crate) text_channels: Vec<ChannelEntry>,
    /// Voice channels in the server's order.
    pub(crate) voice_channels: Vec<ChannelEntry>,
    /// The shown account's direct conversations' badges, by channel.
    pub(crate) direct_badges: BTreeMap<Uuid, Badge>,
    /// The people the shown account blocks: their conversations are not in
    /// Direct's list, so its Blocked list shows them.
    pub(crate) blocked: Vec<BlockedPerson>,
    /// The shown account's own profile, once its resources are read.
    pub(crate) own: Option<OwnProfile>,
    /// The server's badge: its shown account's unread and mentions in the
    /// server's channels (its DMs are Direct's).
    pub(crate) badge: Badge,
}

/// The account a server's channel list belongs to.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct AccountEntry {
    pub(crate) id: AccountId,
    /// Its display name: the nickname, or the username without one.
    pub(crate) name: String,
    pub(crate) username: String,
}

impl AccountEntry {
    fn of(saved: &SavedAccount) -> AccountEntry {
        AccountEntry {
            id: saved.id,
            name: saved
                .display_name
                .clone()
                .unwrap_or_else(|| saved.username.clone()),
            username: saved.username.clone(),
        }
    }
}

/// A channel row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChannelEntry {
    /// The server's identity for it: the row's key.
    pub(crate) id: String,
    pub(crate) name: String,
    /// Its description, when it has one (§8: shown as the channel opens).
    pub(crate) topic: Option<String>,
    pub(crate) badge: Badge,
    /// The account's notification mode in it, as the server holds it; none
    /// for a value this client does not know.
    pub(crate) notify: Option<NotifyMode>,
}

/// A channel's notification mode (`docs/design.md` §8, D9 additions).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum NotifyMode {
    All,
    Mentions,
    Off,
}

impl NotifyMode {
    /// The three, in the menu's order.
    pub(crate) const ALL: [NotifyMode; 3] =
        [NotifyMode::All, NotifyMode::Mentions, NotifyMode::Off];

    /// The mode the server holds for a channel; a channel never set is
    /// Mentions only, as the backend answers it.
    fn of(mode: Option<&BackendMode>) -> Option<NotifyMode> {
        match mode {
            Some(BackendMode::All) => Some(NotifyMode::All),
            Some(BackendMode::OnlyMentions) | None => Some(NotifyMode::Mentions),
            Some(BackendMode::Off) => Some(NotifyMode::Off),
            Some(_) => None,
        }
    }

    /// The backend's spelling, for `update_channel_settings`.
    pub(crate) fn backend(self) -> BackendMode {
        match self {
            NotifyMode::All => BackendMode::All,
            NotifyMode::Mentions => BackendMode::OnlyMentions,
            NotifyMode::Off => BackendMode::Off,
        }
    }
}

/// A person the account blocks, as Direct's Blocked list shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BlockedPerson {
    pub(crate) id: Uuid,
    /// Their nickname or username; none when the account does not know it.
    pub(crate) name: Option<String>,
}

/// What one account session's resources say about its server.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct ServerResources {
    pub(crate) name: Option<String>,
    pub(crate) owner: Option<String>,
    pub(crate) icon: Option<Arc<[u8]>>,
    /// How many people the server says it has.
    pub(crate) people: Option<u64>,
    pub(crate) text_channels: Vec<ChannelEntry>,
    pub(crate) voice_channels: Vec<ChannelEntry>,
    /// Each direct conversation's badge, by channel.
    pub(crate) direct_badges: BTreeMap<Uuid, Badge>,
    /// The people the account blocks, in the backend's order.
    pub(crate) blocked: Vec<BlockedPerson>,
    /// The account's own profile.
    pub(crate) own: OwnProfile,
}

/// Builds the rail from the registry and the resources of each server's
/// account.
pub(crate) fn project(
    registry: &RegistrySnapshot,
    resources: &HashMap<AccountId, ServerResources>,
    badges: &ServerBadgesSnapshot,
) -> ServerList {
    let account_badges = &badges.accounts;
    let servers: Vec<ServerEntry> = registry
        .servers
        .iter()
        .map(|saved| {
            let id = saved.address.id();
            let account = shown_account(&registry.accounts, id);
            let found = account.and_then(|account| resources.get(&account.id));
            let address = shown_address(saved.address.as_str()).to_owned();
            ServerEntry {
                id,
                name: found
                    .and_then(|found| found.name.clone())
                    .unwrap_or_else(|| address.clone()),
                address,
                url: saved.address.as_str().to_owned(),
                host: url::Url::parse(saved.address.as_str())
                    .ok()
                    .and_then(|url| url.host_str().map(str::to_ascii_lowercase)),
                owner: found.and_then(|found| found.owner.clone()),
                people: found.and_then(|found| found.people),
                icon: found.and_then(|found| found.icon.clone()),
                account: account.map(AccountEntry::of),
                accounts: registry
                    .accounts
                    .iter()
                    .filter(|account| account.id.server() == id)
                    .map(AccountEntry::of)
                    .collect(),
                text_channels: found
                    .map(|found| found.text_channels.clone())
                    .unwrap_or_default(),
                voice_channels: found
                    .map(|found| found.voice_channels.clone())
                    .unwrap_or_default(),
                direct_badges: found
                    .map(|found| found.direct_badges.clone())
                    .unwrap_or_default(),
                blocked: found.map(|found| found.blocked.clone()).unwrap_or_default(),
                own: found.map(|found| found.own.clone()),
                // The shown account's server channels, so the tile always
                // agrees with the rows below it, active account or not; its
                // DMs count on Direct instead.
                badge: account
                    .and_then(|account| account_badges.get(&account.id))
                    .map(|badges| Badge::of_aggregate(&badges.channels))
                    .unwrap_or_default(),
            }
        })
        .collect();
    // The accounts the DM list holds: each server's shown one with an open
    // session (its resources read), so a signed-out one makes no part of
    // the count unknown.
    let direct = badges.direct_messages(
        servers
            .iter()
            .filter_map(|server| server.account.as_ref())
            .map(|account| &account.id)
            .filter(|account| resources.contains_key(*account)),
    );
    let account_badges = account_badges
        .iter()
        .map(|(account, badges)| (*account, Badge::of_aggregate(&badges.all)))
        .collect();
    ServerList {
        servers,
        direct: Badge::of_aggregate(&direct),
        account_badges,
    }
}

/// The account the channel list shows for server `id`: the active one, else
/// the first saved.
pub(crate) fn shown_account(accounts: &[SavedAccount], id: ServerId) -> Option<&SavedAccount> {
    let mut on_server = accounts.iter().filter(|account| account.id.server() == id);
    let first = on_server.clone().next();
    on_server.find(|account| account.active).or(first)
}

/// Groups named text and voice channels, preserving backend order within each
/// group, each with its badge from `badges` (none without an image).
pub(crate) fn channels<'a>(
    all: impl IntoIterator<Item = &'a ChannelRecord>,
    badges: Option<&BadgesSnapshot>,
) -> (Vec<ChannelEntry>, Vec<ChannelEntry>) {
    let mut text = Vec::new();
    let mut voice = Vec::new();
    for channel in all {
        let Some(name) = &channel.name else {
            continue;
        };
        let rows = match channel.kind {
            ChannelKind::Text => &mut text,
            ChannelKind::Voice => &mut voice,
            ChannelKind::Category => continue,
        };
        let badge = badges
            .and_then(|badges| badges.channels.get(&channel.id))
            .map(|badges| Badge::of_channel(badges))
            .unwrap_or_default();
        rows.push(ChannelEntry {
            id: channel.id.to_string(),
            name: name.clone(),
            topic: channel
                .topic
                .clone()
                .filter(|topic| !topic.trim().is_empty()),
            badge,
            notify: NotifyMode::of(channel.notification_settings.as_ref()),
        });
    }
    (text, voice)
}

/// Runs until the client closes: posts the server list now, then again each
/// time the registry, the set of sessions or a shown account's resources
/// change it.
pub(crate) async fn run<S: 'static>(
    client: ClientHandle,
    updates: Updates<S>,
    apply: fn(&mut S, ServerList, &mut rune::Tx) -> bool,
) {
    let mut registry = client.subscribe_registry();
    let mut sessions = client.subscribe_session_changes();
    let badges = ServerListService::new(client.clone()).subscribe_badges();
    let mut server_badges = badges.snapshot;
    let mut badge_changes = badges.stream;
    let mut icons = Icons::default();
    let mut posted = None;
    loop {
        let snapshot = Arc::clone(&registry.borrow_and_update());
        sessions.borrow_and_update();
        // Rebuilt on every pass; dropping the old set stops its waits.
        let mut resource_changes = JoinSet::new();
        let resources = read_resources(&client, &snapshot, &mut icons, &mut resource_changes);
        let list = project(&snapshot, &resources, &server_badges);
        if posted.as_ref() != Some(&list) {
            posted = Some(list.clone());
            updates.send_tx(move |state, tx| apply(state, list, tx));
        }
        let woken = tokio::select! {
            changed = registry.changed() => if changed.is_err() { return } else { Wake::Change },
            changed = sessions.changed() => if changed.is_err() { return } else { Wake::Change },
            // One badge change wakes both this stream and the shown
            // account's badge watch: two passes, the second one complete. The
            // stream keeps its pending read across select! rounds.
            update = badge_changes.next() => match update {
                Some(update) => {
                    server_badges = update.snapshot;
                    Wake::Change
                }
                // The client closed: the subscription ends with it.
                None => return,
            },
            Some(_) = resource_changes.join_next(), if !resource_changes.is_empty() => Wake::Change,
            Some(fetched) = icons.fetches.join_next(), if !icons.fetches.is_empty() => {
                if let Ok(fetch) = fetched {
                    icons.fetch_ended(fetch);
                }
                Wake::IconFetched
            }
        };
        if woken == Wake::Change {
            icons.ask_unanswered_again();
        }
    }
}

/// What woke the watch.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wake {
    /// The registry, the sessions, a badge or an account's resources.
    Change,
    /// An icon fetch ended. It changes nothing to ask again for: a fetch
    /// that fails at once would otherwise ask, and fail, in a busy loop.
    IconFetched,
}

/// Each shown account's server icon, fetched through its media store once
/// per run, refreshing its cached copy so a changed icon shows on the next
/// start. A fetch that gets no answer is asked again on the next change.
#[derive(Default)]
struct Icons {
    /// Accounts whose icon was asked for, fetched or not.
    asked: HashSet<AccountId>,
    /// Accounts whose fetch got no answer: asked again on the next change.
    unanswered: HashSet<AccountId>,
    fetched: HashMap<AccountId, Arc<[u8]>>,
    /// Fetches still running; kept across passes.
    fetches: JoinSet<IconFetch>,
}

/// One fetch's outcome.
struct IconFetch {
    account: AccountId,
    bytes: Option<Arc<[u8]>>,
    /// Whether the media store answered at all; without an answer the icon
    /// is asked for again.
    answered: bool,
}

impl Icons {
    fn fetch_ended(&mut self, fetch: IconFetch) {
        match fetch.bytes {
            Some(bytes) => {
                self.fetched.insert(fetch.account, bytes);
            }
            // No answer (signed out, offline): asked again on the next change.
            None if !fetch.answered => {
                self.unanswered.insert(fetch.account);
            }
            None => {}
        }
    }

    /// Something changed: the icons that got no answer are asked again.
    fn ask_unanswered_again(&mut self) {
        for account in self.unanswered.drain() {
            self.asked.remove(&account);
        }
    }

    /// The icon fetched for `account`, asking for it the first time.
    fn for_account(&mut self, account: AccountId, session: &Session) -> Option<Arc<[u8]>> {
        if self.asked.insert(account) {
            let media = session.media();
            self.fetches.spawn(async move {
                let fetched = media
                    .fetch(MediaSource::ServerIcon, true)
                    .await
                    .inspect_err(|error| log::debug!("no server icon: {error}"));
                let answered = fetched.is_ok();
                let bytes = fetched
                    .ok()
                    .map(|data| data.value.bytes)
                    .filter(|bytes| !bytes.is_empty() && bytes.len() <= MAX_ICON_BYTES);
                if let Some(bytes) = &bytes {
                    log::debug!("fetched a server icon of {} bytes", bytes.len());
                }
                IconFetch {
                    account,
                    bytes,
                    answered,
                }
            });
        }
        self.fetched.get(&account).cloned()
    }
}

/// Reads the resources of each server's shown account, and queues a wait for
/// their next change in `changes`.
fn read_resources(
    client: &ClientHandle,
    registry: &RegistrySnapshot,
    icons: &mut Icons,
    changes: &mut JoinSet<()>,
) -> HashMap<AccountId, ServerResources> {
    let mut found = HashMap::new();
    for saved in &registry.servers {
        let Some(account) = shown_account(&registry.accounts, saved.address.id()) else {
            continue;
        };
        // A session not restored yet arrives with a session change.
        let Ok(session) = client.session(account.id) else {
            continue;
        };
        let snapshot = Arc::clone(&wait_for_change(session.subscribe_resources(), changes));
        let badges = Arc::clone(&wait_for_change(session.subscribe_badges(), changes));
        // An image from an earlier connection is stale until the SDK
        // recounts for this one, as the aggregate already treats it.
        let current = (badges.version != 0 && badges.generation == session.generation())
            .then_some(badges.as_ref());
        let icon = icons.for_account(account.id, &session);
        let mut read = resources(&snapshot, current, icon);
        read.own = OwnProfile::of(&snapshot, account.id.user());
        found.insert(account.id, read);
    }
    found
}

/// The watch's current value, with a wait for its next change queued in
/// `changes`.
fn wait_for_change<T: Clone + Send + Sync + 'static>(
    mut watch: watch::Receiver<T>,
    changes: &mut JoinSet<()>,
) -> T {
    let current = watch.borrow_and_update().clone();
    changes.spawn(async move {
        if watch.changed().await.is_err() {
            // A closed session never changes again; the session change that
            // closed it wakes the loop instead.
            std::future::pending::<()>().await;
        }
    });
    current
}

fn resources(
    snapshot: &ResourceSnapshot,
    badges: Option<&BadgesSnapshot>,
    icon: Option<Arc<[u8]>>,
) -> ServerResources {
    let server = snapshot.server.as_deref();
    let (text_channels, voice_channels) = channels(snapshot.channels.iter(), badges);
    let direct_badges = snapshot
        .dms
        .iter()
        .filter_map(|dm| {
            let badge = badges?.channels.get(&dm.id)?;
            Some((dm.id, Badge::of_channel(badge)))
        })
        .collect();
    ServerResources {
        name: server
            .and_then(|server| server.name.clone())
            .filter(|name| !name.trim().is_empty()),
        owner: server.and_then(|server| server.owner_username.clone()),
        icon,
        people: server
            .and_then(|server| server.member_count)
            .and_then(|count| u64::try_from(count).ok()),
        text_channels,
        voice_channels,
        direct_badges,
        blocked: snapshot
            .blocks
            .iter()
            .map(|id| {
                let user = snapshot.users.get(id);
                BlockedPerson {
                    id,
                    name: user
                        .and_then(|user| {
                            papo_sdk_ui::display_name(
                                user.nickname.as_deref(),
                                user.username.as_deref(),
                            )
                        })
                        .map(str::to_owned),
                }
            })
            .collect(),
        own: OwnProfile::default(),
    }
}

#[cfg(test)]
mod tests;
