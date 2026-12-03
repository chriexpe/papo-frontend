//! The members pane from the shell's side (`docs/design.md` §10, Members pane): which server
//! it lists (the selected one, while one of its channels shows), 👥 and Ctrl+U, the SDK watch
//! that runs only while the pane or its sheet shows, folding a group (remembered per server),
//! a row's card, and the photos of the rows on screen.
//!
//! What the pane keeps is `members_pane`'s; the groups are the SDK's
//! (`PeopleService::member_groups`).

use std::ops::Range;
use std::sync::Arc;

use futures_util::StreamExt;
use papo_sdk::{AccountId, ClientHandle, Uuid};
use papo_sdk_ui::{ListedMember, MemberGroups, MemberGroupsSubscription, PeopleService};
use rune::Tx;
use tokio::sync::oneshot;

use super::Shell;
use crate::device_settings::Write;
use crate::member_folds::MemberGroup;
use crate::members_pane::view::member_row_key;
use crate::members_pane::{Block, MembersPane};
use crate::menu::Placement;
use crate::sdk_bridge::Updates;
use crate::timeline::TimelineKey;

/// Rows past the visible ones whose photos are read too, so a short scroll finds them drawn.
const NEAR_ROWS: usize = 8;

/// Where the pane lists: the selected server, its account, and the shown channel's timeline.
struct Place<'a> {
    server: String,
    name: &'a str,
    account: AccountId,
    key: TimelineKey,
}

impl Shell {
    /// The pane's state.
    pub(crate) fn members(&self) -> &MembersPane {
        &self.members
    }

    fn members_place(&self) -> Option<Place<'_>> {
        if self.nav.picked_dm().is_some() {
            return None;
        }
        let server = self.nav.selected()?;
        let account = server.account.as_ref()?.id;
        let key = self.tabs.shown()?.key;
        (key.account == account).then(|| Place {
            server: server.id.to_string(),
            name: server.name.as_str(),
            account,
            key,
        })
    }

    /// The server the pane lists (its identity as text, which its folds are kept by), while one
    /// of its channels shows.
    pub(crate) fn members_server(&self) -> Option<String> {
        self.members_place().map(|place| place.server)
    }

    /// The listed server's name.
    pub(crate) fn members_server_name(&self) -> Option<&str> {
        self.members_place().map(|place| place.name)
    }

    /// The account the pane lists for.
    pub(crate) fn members_account(&self) -> Option<AccountId> {
        self.members_place().map(|place| place.account)
    }

    /// Whether 👥 shows its pane or sheet now.
    pub(crate) fn members_shown(&self) -> bool {
        self.members_place().is_some()
            && (self.members.docked_shown() || self.members.sheet_shown())
    }

    /// 👥 or Ctrl+U in a server's channel: the pane docks or goes, or the sheet opens or closes.
    /// The keyboard stays where it was.
    pub(crate) fn toggle_members(&mut self, _tx: &mut Tx) {
        if self.members_place().is_none() {
            return;
        }
        self.worked_outside();
        if let Some(server) = self.members_server() {
            self.members.toggle(&server);
        }
        self.sync_members_watch();
    }

    /// Escape or a press outside the sheet closes it; the keyboard goes back where it was, as
    /// the modal returns it.
    pub(crate) fn close_members_sheet(&mut self, _tx: &mut Tx) {
        if self.members.close_sheet() {
            self.members.bump();
            self.sync_members_watch();
        }
    }

    /// The blocks the pane lists for the shown server; none while its account is not watched.
    pub(crate) fn member_blocks(&self) -> Vec<Block> {
        match self.members_place() {
            Some(place) => self.members.blocks(&place.server, place.account),
            None => Vec::new(),
        }
    }

    /// The rows of `block` for the shown server's account.
    pub(crate) fn member_rows(&self, block: Block) -> Option<&imbl::Vector<Arc<ListedMember>>> {
        self.members.rows(block, self.members_account()?)
    }

    /// The window is `width_pt` wide: the pane docks at [`crate::members_pane::WIDE_WINDOW_PT`]
    /// and wider. Returns whether that changed the view.
    pub(crate) fn window_measured(&mut self, width_pt: f32) -> bool {
        let changed = self.members.measured(width_pt);
        if changed {
            self.sync_members_watch();
        }
        changed
    }

    /// Starts the watch the shown pane needs, or stops the one it no longer does. Returns
    /// whether that changed the view.
    pub(super) fn sync_members_watch(&mut self) -> bool {
        let server = self.members_server();
        let left = self.members.left_for(server.as_deref());
        let wanted = self
            .members_shown()
            .then(|| self.members_account())
            .flatten();
        if wanted == self.members.watched() {
            return left;
        }
        let Some(account) = wanted.filter(|&account| !self.members.stalled(account)) else {
            return self.members.unwatch() || left;
        };
        let (ticket, stopped) = self.members.watch(account);
        if let Some(sdk) = &self.sdk {
            sdk.watch(move |client, updates| watch(client, updates, account, ticket, stopped));
        }
        true
    }

    /// A group's header: it folds or unfolds, remembered for this server.
    pub(crate) fn member_group_pressed(&mut self, group: MemberGroup, tx: &mut Tx) {
        let Some(server) = self.members_server() else {
            return;
        };
        let members: usize = self
            .member_blocks()
            .into_iter()
            .filter_map(|block| match block {
                Block::Group { count, .. } => Some(count),
                _ => None,
            })
            .sum();
        let folded = self.members.folds.folded(&server, group, members);
        if let Some(write) = self.members.folds.choose(&server, group, !folded) {
            self.write_member_folds(write, tx);
        }
        self.members.bump();
    }

    /// A row: the person's card beside it; the row gets the keyboard back when it closes.
    pub(crate) fn member_pressed(&mut self, user: Uuid, tx: &mut Tx) {
        let Some(key) = self.members_place().map(|place| place.key) else {
            return;
        };
        let row = member_row_key(user);
        self.open_card(key, user, Placement::Beside(row.clone()), row, tx);
    }

    /// Rows `range` of `block` are on screen: their photos, and a few past them, are read.
    pub(crate) fn member_rows_shown(&mut self, block: Block, range: Range<usize>) -> bool {
        let Some(account) = self.members_account() else {
            return false;
        };
        let near = range.start.saturating_sub(NEAR_ROWS)..range.end.saturating_add(NEAR_ROWS);
        let users: Vec<Uuid> = self
            .members
            .rows(block, account)
            .map(|rows| {
                rows.iter()
                    .skip(near.start)
                    .take(near.len())
                    .map(|row| row.member.id)
                    .collect()
            })
            .unwrap_or_default();
        self.want_avatars(account, users);
        // A photo that lands redraws on its own; the range changes nothing drawn.
        false
    }

    /// Writes the groups' folds, and whatever change waited for it.
    fn write_member_folds(&mut self, write: Write, tx: &mut Tx) {
        self.run_write(
            write,
            |shell, ok, tx| {
                if let Some(next) = shell.members.folds.written(ok) {
                    shell.write_member_folds(next, tx);
                }
            },
            tx,
        );
    }

    /// The folds' write waiting behind the running one, for the window closing.
    pub(super) fn member_folds_pending(&self) -> Option<Write> {
        self.members.folds.pending_write()
    }
}

/// Posts `account`'s member groups to the pane as watch `ticket` until `stopped` fires (the
/// pane hid, or lists another account) or the session closes.
async fn watch(
    client: ClientHandle,
    updates: Updates<Shell>,
    account: AccountId,
    ticket: u64,
    mut stopped: oneshot::Receiver<()>,
) {
    let Ok(session) = client.session(account) else {
        ended(&updates, account, ticket);
        return;
    };
    let MemberGroupsSubscription {
        snapshot,
        mut stream,
    } = PeopleService::new(session).member_groups();
    post(&updates, account, ticket, snapshot);
    loop {
        let next = tokio::select! {
            _ = &mut stopped => return,
            next = stream.next() => next,
        };
        // The session closed: the pane stops listing it.
        let Some(groups) = next else {
            ended(&updates, account, ticket);
            return;
        };
        post(&updates, account, ticket, groups);
    }
}

/// The watch ended without being stopped: it goes, and waits for its account to post again.
fn ended(updates: &Updates<Shell>, account: AccountId, ticket: u64) {
    updates.send(move |shell| shell.members.ended(account, ticket));
}

fn post(updates: &Updates<Shell>, account: AccountId, ticket: u64, groups: Arc<MemberGroups>) {
    updates.send(move |shell| shell.members.posted(account, ticket, groups));
}
