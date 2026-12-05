//! Server settings from the shell's side (`docs/design.md` §8, Server settings): the server
//! pill's ⚙ opens them (it shows only when the account may use a page: Christian,
//! 2026-12-03), the account's resources are watched while they show, and what they show is
//! built from those resources and the account's capabilities.
//!
//! Capabilities follow the resources: a page the account may no longer use goes (the panel
//! moves to one it may use, or closes when none is left). While they are not known (a
//! reconnect) the last known ones hold, so the panel neither closes nor flickers; the backend
//! authorizes every change anyway.
//!
//! Owns opening, the watch and the facts; the rows are `settings::rows::server*`', what a row
//! does `server_settings_rows`', `server_settings_choices`' and `server_settings_send`'.

use std::cell::OnceCell;
use std::sync::Arc;

use futures_util::StreamExt;
use papo_sdk::permissions::global_permissions;
use papo_sdk::{AccountId, ClientHandle, ResourceSnapshot};
use papo_sdk_ui::ServerCapabilities;
use rune::Tx;
use tokio::sync::oneshot;

use super::Shell;
use super::server_settings_facts as facts;
use crate::sdk_bridge::Updates;
use crate::settings::rows::server::{NewChannelFacts, PersonFacts, ServerFacts, WebhookList};
use crate::settings::{PageId, SEARCH_KEY, Scope, SettingsPanel};

/// The account's resources, watched while server settings show.
pub(crate) struct AdminWatch {
    pub(super) account: AccountId,
    pub(super) ticket: u64,
    _stop: oneshot::Sender<()>,
    pub(super) resources: Option<Arc<ResourceSnapshot>>,
    /// The last capabilities that were known.
    capabilities: Option<ServerCapabilities>,
    /// The people `resources` lists, built when a page first needs them.
    people: OnceCell<Arc<[PersonFacts]>>,
    /// The Emoji page's list as last built, and the search its images were asked for.
    pub(super) emoji: std::cell::RefCell<Option<super::server_settings_emoji::EmojiCache>>,
    pub(super) emoji_query: Option<String>,
    /// The server's webhooks as read, and the open webhook's image.
    pub(super) webhooks: super::server_settings_webhook_reads::WebhookReads,
    /// The Audit log as read.
    pub(super) audit: super::server_settings_audit::AuditReads,
}

/// The account's capabilities in `resources`, when its permissions are known there.
fn capabilities(resources: &ResourceSnapshot, account: AccountId) -> Option<ServerCapabilities> {
    global_permissions(resources, account.user())
        .ok()
        .map(ServerCapabilities::from_grants)
}

impl Shell {
    /// The selected server's account, and whether it may use a server settings page, by the
    /// resources the shown conversation holds: ⚙ shows only then.
    pub(crate) fn server_settings_allowed(&self) -> bool {
        let Some(account) = self
            .nav
            .selected()
            .and_then(|server| server.account.as_ref())
        else {
            return false;
        };
        let watched = self
            .server_admin
            .as_ref()
            .filter(|watch| watch.account == account.id)
            .and_then(|watch| watch.capabilities);
        let shown = || {
            let open = self
                .tabs
                .shown()
                .filter(|open| open.key.account == account.id)?;
            capabilities(open.resources.as_deref()?, account.id)
        };
        watched
            .or_else(shown)
            // Any page it may use: a role that only bans, manages roles or webhooks has one too.
            .is_some_and(|can| !crate::settings::rows::server::server_pages(can).is_empty())
    }

    /// The server pill's ⚙: server settings open for the selected server's account, or close.
    pub(crate) fn toggle_server_settings(&mut self, tx: &mut Tx) {
        if self.settings_held() {
            return;
        }
        if self
            .settings
            .as_ref()
            .is_some_and(|panel| panel.scope() != Scope::App)
        {
            self.close_settings();
            tx.focus(crate::channel_pane::SERVER_OPTIONS_KEY, true);
            tx.instant();
            return;
        }
        let Some(account) = self
            .nav
            .selected()
            .and_then(|server| server.account.as_ref())
            .map(|account| account.id)
        else {
            return;
        };
        self.close_settings();
        self.nav.menu = None;
        self.settings = Some(SettingsPanel::for_server(account));
        self.watch_server_admin(account);
        tx.focus(SEARCH_KEY, true);
        tx.instant();
    }

    /// Watches `account`'s resources for server settings; the earlier watch stops.
    fn watch_server_admin(&mut self, account: AccountId) {
        let (stop, stopped) = oneshot::channel();
        self.admin_tickets += 1;
        let ticket = self.admin_tickets;
        // Until the first post, the shown conversation's resources stand in.
        let resources = self
            .tabs
            .shown()
            .filter(|open| open.key.account == account)
            .and_then(|open| open.resources.clone());
        let capabilities = resources
            .as_deref()
            .and_then(|resources| capabilities(resources, account));
        self.server_admin = Some(AdminWatch {
            account,
            ticket,
            _stop: stop,
            resources,
            capabilities,
            people: OnceCell::new(),
            emoji: std::cell::RefCell::new(None),
            emoji_query: None,
            webhooks: super::server_settings_webhook_reads::WebhookReads::default(),
            audit: super::server_settings_audit::AuditReads::default(),
        });
        self.fit_server_page();
        if let Some(sdk) = &self.sdk {
            sdk.watch(move |client, updates| watch(client, updates, account, ticket, stopped));
        }
    }

    /// The running watch's ticket: the headless tests.
    #[cfg(test)]
    pub(crate) fn server_admin_ticket(&self) -> Option<u64> {
        self.server_admin.as_ref().map(|watch| watch.ticket)
    }

    /// Resources posted as the watch would post them: the headless tests.
    #[cfg(test)]
    pub(crate) fn server_admin_posted_for_test(
        &mut self,
        account: AccountId,
        ticket: u64,
        resources: Arc<ResourceSnapshot>,
    ) -> bool {
        self.admin_posted(account, ticket, resources)
    }

    /// The watch stops with the panel.
    pub(super) fn stop_server_admin(&mut self) {
        self.server_admin = None;
    }

    /// Watch `ticket` for `account` posted its resources; returns whether the view changed.
    fn admin_posted(
        &mut self,
        account: AccountId,
        ticket: u64,
        resources: Arc<ResourceSnapshot>,
    ) -> bool {
        if !self
            .server_admin
            .as_ref()
            .is_some_and(|watch| watch.account == account && watch.ticket == ticket)
        {
            return false;
        }
        self.server_admin_resources(account, resources)
    }

    /// `account`'s resources as the SDK published them (its watch, or a confirmed change's
    /// answer); returns whether what server settings show changed.
    pub(super) fn server_admin_resources(
        &mut self,
        account: AccountId,
        resources: Arc<ResourceSnapshot>,
    ) -> bool {
        let Some(watch) = self
            .server_admin
            .as_mut()
            .filter(|watch| watch.account == account)
        else {
            return false;
        };
        let known = capabilities(&resources, account);
        let changed = known.is_some_and(|known| watch.capabilities != Some(known))
            || watch
                .resources
                .as_deref()
                .is_none_or(|old| shows_differently(old, &resources));
        if let Some(known) = known {
            watch.capabilities = Some(known);
        }
        watch.resources = Some(resources);
        watch.people = OnceCell::new();
        if changed {
            self.fit_server_page();
        }
        changed
    }

    /// The panel shows a page the account may use: the first one when the shown one went, or
    /// it closes when none is left.
    pub(super) fn fit_server_page(&mut self) {
        let (Some(facts), Some(page)) = (
            self.server_facts(),
            self.settings.as_ref().map(SettingsPanel::page),
        ) else {
            return;
        };
        if facts.capabilities.is_none() {
            return;
        }
        // A channel missing while the channel list is being read again (a reconnect) is not
        // deleted: its page stays.
        let deleted = facts.census_complete
            && matches!(page, PageId::ServerChannel(id) if facts.channel(id).is_none());
        // A role's pages for a role that is gone (deleted elsewhere) go back to Roles.
        let role_gone = facts.census_complete
            && matches!(
                page,
                PageId::ServerRole(id) | PageId::ServerRolePeople(id) | PageId::ServerRoleColour(id)
                    if facts.role(id).is_none()
            );
        // A webhook revoked elsewhere: its page goes back to Webhooks once the list says so.
        let webhook_gone = matches!(facts.webhooks, WebhookList::Ready(_))
            && matches!(page, PageId::ServerWebhook(id) if facts.webhook(id).is_none());
        let next = if !facts.allows(page) {
            facts.pages().first().copied()
        } else if deleted {
            Some(PageId::ServerChannels)
        } else if role_gone {
            Some(PageId::ServerRoles)
        } else if webhook_gone {
            Some(PageId::ServerWebhooks)
        } else {
            return;
        };
        match (next, self.settings.as_mut()) {
            (Some(next), Some(panel)) => {
                panel.go(next);
                self.page_opened(next);
            }
            _ => self.close_settings(),
        }
    }

    /// What server settings show, while they show.
    pub(crate) fn server_facts(&self) -> Option<ServerFacts> {
        let panel = self.settings.as_ref()?;
        let account = panel.scope().server_account()?;
        let watch = self
            .server_admin
            .as_ref()
            .filter(|watch| watch.account == account)?;
        let resources = watch.resources.as_deref();
        let server = resources.and_then(|resources| resources.server.as_deref());
        let name = server
            .and_then(|server| server.name.clone())
            .or_else(|| {
                self.nav
                    .servers()
                    .get(account.server())
                    .map(|entry| entry.name.clone())
            })
            .unwrap_or_default();
        let form = &panel.new_channel;
        let mut facts = ServerFacts {
            name,
            public: server.and_then(|server| server.public),
            capabilities: watch.capabilities,
            channels: resources.map(facts::channels).unwrap_or_default(),
            roles: resources.map(facts::roles).unwrap_or_default(),
            // Only the pages that list people read them, built once per snapshot.
            people: match (watch.resources.as_deref(), panel.page()) {
                (
                    Some(resources),
                    PageId::ServerPeople | PageId::ServerRolePeople(_) | PageId::ServerAudit,
                ) => Arc::clone(
                    watch
                        .people
                        .get_or_init(|| facts::people(resources, account)),
                ),
                _ => Arc::from([]),
            },
            search: crate::settings::search::fold(panel.list_search.text.trim()),
            emoji: if panel.page() == PageId::ServerEmoji {
                self.server_emoji(account)
            } else {
                Arc::from([])
            },
            emoji_known: self.catalog(account).is_some(),
            emoji_name: panel.emoji_draft.name.text.trim().to_owned(),
            emoji_picked: panel.emoji_draft.picture.is_some(),
            webhooks: watch.webhooks.list.clone(),
            made_webhook: panel.made_webhook.clone(),
            new_webhook: (
                panel.new_webhook.name.text.trim().to_owned(),
                panel.new_webhook.channel,
            ),
            server_url: super::server_settings_webhooks::server_url(self, account),
            emoji_count: self
                .catalog(account)
                .map_or(0, |catalog| catalog.emojis.len()),
            colour_draft: panel.role_colour.draft,
            asking: panel.asking,
            waiting: panel.waiting,
            census_complete: resources.is_some_and(|resources| resources.channel_census_complete),
            new_channel: NewChannelFacts {
                name: form.name.text.trim().to_owned(),
                voice: form.kind == crate::settings::scope::NewChannelKind::Voice,
                parent: form.parent,
            },
            audit: Arc::default(),
        };
        if panel.page() == PageId::ServerAudit {
            facts.audit = self.audit_view(&facts);
        }
        Some(facts)
    }

    /// The server's image and the open webhook's, as server settings show them.
    pub(crate) fn server_settings_pictures(&self) -> Option<super::Pictures> {
        let account = self.settings.as_ref()?.scope().server_account()?;
        // The server's image in the photo's place (the nav's tile, Overview's row); the open
        // webhook's image in the banner's, which server settings don't otherwise use.
        Some(super::Pictures {
            avatar: self.icons.get(&account.server()).cloned(),
            banner: self.webhook_picture(),
        })
    }
}

/// Whether server settings show something else from `new` than from `old`: the server, its
/// channels, roles or people (presence and messages are elsewhere).
fn shows_differently(old: &ResourceSnapshot, new: &ResourceSnapshot) -> bool {
    old.server != new.server
        || old.channel_census_complete != new.channel_census_complete
        || new.channels.diff_keys(&old.channels).next().is_some()
        || new.roles.diff_keys(&old.roles).next().is_some()
        || new.users.diff_keys(&old.users).next().is_some()
        || !new.members.same_order(&old.members)
}

/// Posts `account`'s resources to server settings as watch `ticket` until `stopped` fires.
async fn watch(
    client: ClientHandle,
    updates: Updates<Shell>,
    account: AccountId,
    ticket: u64,
    mut stopped: oneshot::Receiver<()>,
) {
    let Ok(session) = client.session(account) else {
        return;
    };
    let mut resources = tokio_stream_of(session.subscribe_resources());
    loop {
        let next = tokio::select! {
            _ = &mut stopped => return,
            next = resources.next() => next,
        };
        let Some(next) = next else {
            return;
        };
        updates.send_tx(move |shell, tx| {
            let changed = shell.admin_posted(account, ticket, next);
            // No input caused it, so Rune would land it at once: a channel that moved (here
            // or by another admin) would jump. Its keyed row slides to its place instead.
            if changed {
                tx.animated();
            }
            changed
        });
    }
}

/// The watch's values as a stream: the current one first, then each change.
fn tokio_stream_of(
    mut source: tokio::sync::watch::Receiver<Arc<ResourceSnapshot>>,
) -> impl futures_util::Stream<Item = Arc<ResourceSnapshot>> + Unpin {
    let first = Arc::clone(&source.borrow_and_update());
    let rest = futures_util::stream::unfold(source, |mut source| async move {
        source.changed().await.ok()?;
        let next = Arc::clone(&source.borrow_and_update());
        Some((next, source))
    });
    Box::pin(futures_util::stream::once(async move { first }).chain(rest))
}
