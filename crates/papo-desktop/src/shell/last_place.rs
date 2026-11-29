//! The last place from the shell's side (`docs/papo-desktop.md` §7, D9c):
//! a relaunch opens where Papo was, a server with its last channel (each
//! server keeps its own, for the account it shows) or Direct with the
//! conversation open in it.
//!
//! Owns reading the SDK's remembered place once the SDK opens, applying it
//! when the rail has its servers, and remembering each place shown after
//! that (`ClientHandle::remember_*`).
//!
//! - **Before the restore resolves nothing is remembered**, so a place the
//!   app only fell back to (the first server, a server's first channel)
//!   never replaces the last one. When the read fails, nothing is
//!   remembered until the person picks a place.
//! - **A place chosen before the restore applies wins over it**, such as a
//!   notification clicked at launch.
//! - **The restored conversation waits for Direct's list** while Direct
//!   shows nothing else, and counts as the place meanwhile.
//! - **Writes are numbered**, so one that lands after a later one is
//!   dropped, and they go through the exit fence (`Sdk::finish`).
//!
//! The account each server shows is the SDK's active account, which the
//! restore leaves alone.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use papo_sdk::{AccountId, LastConversation, LastPlace, RememberedPlace, ServerId, Uuid};
use papo_sdk_ui::DirectMessageId;
use rune::Tx;

use super::Shell;

/// The last place as the shell holds it.
#[derive(Default)]
pub(crate) struct LastPlaceState {
    restore: Restore,
    /// The place last sent to be remembered.
    recorded: Option<Record>,
    /// The conversation the restore reopens, until Direct's list holds it
    /// or the person goes elsewhere.
    conversation: Option<DirectMessageId>,
    /// Each account's last channel, as read and since remembered: a server
    /// that switches accounts opens the new account's.
    channels: HashMap<AccountId, Uuid>,
    /// The number of the last write sent: a queued write older than it
    /// has nothing to keep.
    latest: Arc<AtomicU64>,
    /// Held across each write, so two never run at once.
    writing: Arc<tokio::sync::Mutex<()>>,
}

/// Where the restore stands.
#[derive(Default)]
enum Restore {
    /// The SDK has not answered yet.
    #[default]
    Loading,
    /// Read, waiting for the rail's servers.
    Read(RememberedPlace),
    /// Applied: places shown from now on are remembered.
    Applied,
    /// The read failed: the place stored may still be good, so only a
    /// place the person picks replaces it.
    Unread,
}

/// One place to remember.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Record {
    /// Direct, or a server shown without a picked channel.
    Place(LastPlace),
    /// A channel the account shows, and so its server.
    Channel(AccountId, Uuid),
}

impl Shell {
    /// Reads the remembered place (`sdk_opened`).
    pub(super) fn load_last_place(&mut self) {
        let Some(sdk) = &self.sdk else {
            return;
        };
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let read = client.remembered_place().await;
            updates.send_tx(move |shell, tx| {
                match read {
                    Ok(remembered) => {
                        shell.last_place.restore = Restore::Read(remembered);
                        shell.restore_place(tx);
                    }
                    Err(error) => {
                        log::warn!("the last place was not read: {error}");
                        shell.last_place.restore = Restore::Unread;
                    }
                }
                true
            });
        });
    }

    /// Applies the remembered place once both it and the rail's servers are
    /// here (`servers_changed`, and the read's answer). It applies once.
    pub(super) fn restore_place(&mut self, tx: &mut Tx) {
        if self.nav.servers().servers.is_empty()
            || !matches!(self.last_place.restore, Restore::Read(_))
        {
            return;
        }
        let Restore::Read(remembered) =
            std::mem::replace(&mut self.last_place.restore, Restore::Applied)
        else {
            return;
        };
        self.last_place.channels = remembered
            .channels
            .iter()
            .map(|last| (last.account, last.channel))
            .collect();
        for (server, account) in self.server_accounts() {
            if let Some(channel) = self.last_place.channels.get(&account) {
                self.nav.restore_channel(server, channel.to_string());
            }
        }
        if !self.nav.chosen() {
            self.open_remembered(remembered.place, tx);
        }
        self.sync_timeline(Some(tx));
    }

    /// Opens `place`: its server, or Direct and, once listed, its
    /// conversation.
    fn open_remembered(&mut self, place: Option<LastPlace>, tx: &mut Tx) {
        match place {
            Some(LastPlace::Server(server)) => self.nav.select_server(server),
            Some(LastPlace::Direct { conversation }) => {
                self.nav.select_direct();
                let shown = conversation.filter(|conversation| {
                    self.server_accounts()
                        .iter()
                        .any(|(_, account)| *account == conversation.account)
                });
                self.last_place.conversation = shown.map(|conversation| DirectMessageId {
                    account: conversation.account,
                    channel: conversation.channel,
                });
                self.pick_restored_conversation(tx);
            }
            // A place this build doesn't know: the app's own start.
            Some(_) | None => {}
        }
    }

    /// Picks the restored conversation once Direct's list holds it, while
    /// Direct shows nothing else (`direct_posted`). Returns whether it did.
    pub(super) fn pick_restored_conversation(&mut self, tx: &mut Tx) -> bool {
        let Some(id) = self.last_place.conversation.clone() else {
            return false;
        };
        let Some(row) = self.direct.iter().find(|row| row.id == id).cloned() else {
            // The account's conversations are listed without it: it was
            // closed or deleted since.
            if self.direct.iter().any(|row| row.id.account == id.account) {
                self.last_place.conversation = None;
            }
            return false;
        };
        self.last_place.conversation = None;
        self.pick_dm(row, tx);
        true
    }

    /// Each server and the account it shows.
    pub(super) fn server_accounts(&self) -> Vec<(ServerId, AccountId)> {
        self.nav
            .servers()
            .servers
            .iter()
            .filter_map(|server| {
                server
                    .account
                    .as_ref()
                    .map(|account| (server.id, account.id))
            })
            .collect()
    }

    /// The rail's servers changed from showing `before`: a server that shows
    /// another account now opens that account's last channel.
    pub(super) fn accounts_switched(&mut self, before: &[(ServerId, AccountId)]) {
        if !matches!(self.last_place.restore, Restore::Applied | Restore::Unread) {
            return;
        }
        for (server, account) in self.server_accounts() {
            let switched = before
                .iter()
                .any(|(was_server, was)| *was_server == server && *was != account);
            if switched {
                let channel = self.last_place.channels.get(&account).map(Uuid::to_string);
                self.nav.account_switched(server, channel);
            }
        }
    }

    /// Remembers the place shown now, when it changed and the restore
    /// resolved (`sync_timeline`).
    pub(super) fn sync_last_place(&mut self) {
        match self.last_place.restore {
            Restore::Applied => {}
            Restore::Unread if self.nav.chosen() => {}
            Restore::Loading | Restore::Read(_) | Restore::Unread => return,
        }
        // The restored conversation stays awaited only while Direct shows
        // nothing else.
        if !self.nav.direct_shown() || self.nav.picked_dm().is_some() {
            self.last_place.conversation = None;
        }
        let Some(now) = self.place_now() else {
            return;
        };
        if self.last_place.recorded == Some(now) {
            return;
        }
        self.last_place.recorded = Some(now);
        if let Record::Channel(account, channel) = now {
            self.last_place.channels.insert(account, channel);
        }
        self.remember(now);
    }

    /// The place shown: Direct with its picked (or still awaited)
    /// conversation; a server with the channel picked on it (not one it
    /// only falls back to).
    fn place_now(&self) -> Option<Record> {
        if self.nav.direct_shown() {
            let picked = self.nav.picked_dm().map(|row| row.id.clone());
            let conversation = picked
                .or_else(|| self.last_place.conversation.clone())
                .map(|id| LastConversation::new(id.account, id.channel));
            return Some(Record::Place(LastPlace::Direct { conversation }));
        }
        let server = self.nav.selected()?;
        let picked = self
            .nav
            .picked_channel(server.id)
            .and_then(|channel| Uuid::parse_str(channel).ok());
        match (server.account.as_ref(), picked) {
            (Some(account), Some(channel)) => Some(Record::Channel(account.id, channel)),
            _ => Some(Record::Place(LastPlace::Server(server.id))),
        }
    }

    /// Sends `record` to be remembered, numbered: a queued write that a
    /// later one follows is dropped, so writes never pile up and the last
    /// place shown is the one kept. Sent with `finish`, so a quit right
    /// after still keeps it.
    fn remember(&mut self, record: Record) {
        let Some(sdk) = &self.sdk else {
            return;
        };
        let number = self.last_place.latest.fetch_add(1, Ordering::AcqRel) + 1;
        let latest = Arc::clone(&self.last_place.latest);
        let writing = Arc::clone(&self.last_place.writing);
        sdk.finish(move |client| async move {
            let _one_at_a_time = writing.lock().await;
            if latest.load(Ordering::Acquire) != number {
                return;
            }
            let done = match record {
                Record::Place(place) => client.remember_place(place).await,
                Record::Channel(account, channel) => {
                    client.remember_channel(account, channel).await
                }
            };
            // A place removed meanwhile is nothing to keep.
            if let Err(error) = done {
                log::debug!("the last place was not remembered: {error}");
            }
        });
    }

    /// The SDK's answer, for a headless test (no SDK runs there).
    #[cfg(test)]
    pub(crate) fn place_read(&mut self, remembered: RememberedPlace, tx: &mut Tx) {
        self.last_place.restore = Restore::Read(remembered);
        self.restore_place(tx);
    }

    /// A read that failed, for a headless test.
    #[cfg(test)]
    pub(crate) fn place_unread(&mut self) {
        self.last_place.restore = Restore::Unread;
    }

    /// What would be remembered now, for a headless test: the place
    /// recorded once the restore resolved, else none.
    #[cfg(test)]
    pub(crate) fn place_to_remember(&mut self) -> Option<Record> {
        self.sync_last_place();
        self.last_place.recorded
    }
}
