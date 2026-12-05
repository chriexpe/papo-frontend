//! The members pane (`docs/design.md` §3 and §10, Members pane): the people of the shown
//! channel's server in Online and Offline, each A–Z, beside the conversation at
//! `MEMBERS_WIDTH_PT`. 👥 in the actions pill or Ctrl+U shows or hides it.
//!
//! On a window at least [`WIDE_WINDOW_PT`] wide the pane docks; it starts shown there, and the
//! choice is kept for the window (not across launches, unlike a DM's profile pane). Narrower,
//! 👥 grows the same list as a sheet from the actions pill, over the conversation; Escape, a
//! press outside or leaving the server closes it.
//!
//! The listing is the SDK's (`PeopleService::member_groups`), watched only while the pane or
//! the sheet shows, for the shown server's account; a post of an earlier watch (another
//! server, account or showing) is dropped by its ticket.
//!
//! Owns the pane's state; the view is `view`, the shell's side `shell::members_pane`, and the
//! groups' remembered folds `member_folds`.

use std::sync::Arc;

use imbl::Vector;
use papo_sdk::AccountId;
use papo_sdk_ui::{ListedMember, MemberGroups, MemberListing};
use tokio::sync::oneshot;

use crate::member_folds::{MemberFolds, MemberGroup};

pub(crate) mod view;

/// The narrowest window that docks the pane (`docs/design.md` §3, Narrow windows), in points.
pub(crate) const WIDE_WINDOW_PT: f32 = 1000.0;

/// The pane, or the sheet, as the window shows it.
#[derive(Default)]
pub(crate) struct MembersPane {
    /// 👥's choice on a wide window; none until pressed, when the pane shows.
    docked: Option<bool>,
    /// The sheet is open (only drawn on a narrower window).
    sheet: bool,
    /// The window docks the pane, from its last layout; none before the first.
    wide: Option<bool>,
    /// The server (its identity as text) the open sheet was opened on: leaving it closes it.
    sheet_server: Option<String>,
    /// The account whose watch ended without being stopped (no session, or it closed): not
    /// watched again until its account posts again, so a failing start never loops.
    stalled: Option<AccountId>,
    /// The SDK watch running for the pane, if any.
    watching: Option<Watching>,
    /// The last ticket handed to a watch.
    last_ticket: u64,
    /// The listing the running watch last posted.
    listing: Option<Arc<MemberGroups>>,
    /// Bumped whenever what the rows draw changes, so the list builds its rows again.
    version: u64,
    /// Each server's folded groups.
    pub(crate) folds: MemberFolds,
}

/// One watch of an account's member groups; dropping it stops the watch.
struct Watching {
    account: AccountId,
    ticket: u64,
    _stop: oneshot::Sender<()>,
}

/// One block of the list: a group's header with its rows, or every member without groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Block {
    /// A group: its header, then its rows unless folded.
    Group {
        group: MemberGroup,
        count: usize,
        folded: bool,
    },
    /// Everyone, `count` people, while presence is not known: no header, no count shown.
    Everyone { count: usize },
    /// No roster yet: placeholder rows.
    Loading,
}

impl MembersPane {
    /// The pane docks beside the conversation.
    pub(crate) fn docked_shown(&self) -> bool {
        self.wide == Some(true) && self.docked.unwrap_or(true)
    }

    /// The sheet shows over the conversation.
    pub(crate) fn sheet_shown(&self) -> bool {
        self.wide == Some(false) && self.sheet
    }

    /// 👥 or Ctrl+U on `server`: the pane docks or goes on a wide window, the sheet opens or
    /// closes on a narrower one.
    pub(crate) fn toggle(&mut self, server: &str) {
        if self.wide == Some(false) {
            self.sheet = !self.sheet;
            self.sheet_server = self.sheet.then(|| server.to_owned());
        } else {
            self.docked = Some(!self.docked_shown());
        }
        self.version += 1;
    }

    /// Closes the sheet; returns whether it was open.
    pub(crate) fn close_sheet(&mut self) -> bool {
        self.sheet_server = None;
        std::mem::take(&mut self.sheet)
    }

    /// The shown server is now `server` (none outside a server's channel): a sheet opened on
    /// another closes. Returns whether it did.
    pub(crate) fn left_for(&mut self, server: Option<&str>) -> bool {
        if self.sheet && self.sheet_server.as_deref() != server {
            return self.close_sheet();
        }
        false
    }

    /// The window is `width_pt` wide; returns whether that changed where the pane shows.
    pub(crate) fn measured(&mut self, width_pt: f32) -> bool {
        let wide = Some(width_pt >= WIDE_WINDOW_PT);
        if wide == self.wide {
            return false;
        }
        self.wide = wide;
        // A sheet opened on a narrow window gives way to the docked pane.
        self.close_sheet();
        self.version += 1;
        true
    }

    /// The account the running watch is for.
    pub(crate) fn watched(&self) -> Option<AccountId> {
        self.watching.as_ref().map(|watching| watching.account)
    }

    /// Whether a watch for `account` ended on its own and waits for the account to post again.
    pub(crate) fn stalled(&self, account: AccountId) -> bool {
        self.stalled == Some(account)
    }

    /// `account` posted (its connection or activity moved): a stalled watch may start again.
    pub(crate) fn account_moved(&mut self, account: AccountId) {
        if self.stalled == Some(account) {
            self.stalled = None;
        }
    }

    /// Watch `ticket` for `account` ended without being stopped; returns whether it was the
    /// running one, which then goes with its listing.
    pub(crate) fn ended(&mut self, account: AccountId, ticket: u64) -> bool {
        let current = self
            .watching
            .as_ref()
            .is_some_and(|watching| watching.account == account && watching.ticket == ticket);
        if current {
            self.unwatch();
            self.stalled = Some(account);
        }
        current
    }

    /// A watch for `account` starts: its ticket and what stops it. The earlier watch stops and
    /// its listing goes.
    pub(crate) fn watch(&mut self, account: AccountId) -> (u64, oneshot::Receiver<()>) {
        let (stop, stopped) = oneshot::channel();
        self.last_ticket += 1;
        self.watching = Some(Watching {
            account,
            ticket: self.last_ticket,
            _stop: stop,
        });
        self.listing = None;
        self.version += 1;
        (self.last_ticket, stopped)
    }

    /// The watch stops and its listing goes; returns whether one ran.
    pub(crate) fn unwatch(&mut self) -> bool {
        self.listing = None;
        self.version += 1;
        self.watching.take().is_some()
    }

    /// Watch `ticket` for `account` posted `groups`; returns whether it was the running one.
    pub(crate) fn posted(
        &mut self,
        account: AccountId,
        ticket: u64,
        groups: Arc<MemberGroups>,
    ) -> bool {
        let current = self
            .watching
            .as_ref()
            .is_some_and(|watching| watching.account == account && watching.ticket == ticket);
        if current {
            self.listing = Some(groups);
            self.version += 1;
        }
        current
    }

    /// `groups` posted by the running watch, as the SDK would post them: the headless tests.
    #[cfg(test)]
    pub(crate) fn post_for_test(&mut self, groups: MemberGroups) -> bool {
        let Some((account, ticket)) = self
            .watching
            .as_ref()
            .map(|watching| (watching.account, watching.ticket))
        else {
            return false;
        };
        self.posted(account, ticket, Arc::new(groups))
    }

    /// What the rows draw changed: they build again.
    pub(crate) fn bump(&mut self) {
        self.version += 1;
    }

    /// The number the list's rows are built for.
    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    /// The blocks the list shows for `server` (its folds) on `account`: placeholders while its
    /// watch has posted nothing yet, none while no watch is for that account.
    pub(crate) fn blocks(&self, server: &str, account: AccountId) -> Vec<Block> {
        if self.watched() != Some(account) {
            return Vec::new();
        }
        let Some(groups) = &self.listing else {
            return vec![Block::Loading];
        };
        match &groups.listing {
            MemberListing::Grouped { online, offline } => {
                let members = online.len() + offline.len();
                [
                    (MemberGroup::Online, online.len()),
                    (MemberGroup::Offline, offline.len()),
                ]
                .into_iter()
                .map(|(group, count)| Block::Group {
                    group,
                    count,
                    folded: self.folds.folded(server, group, members),
                })
                .collect()
            }
            MemberListing::Unsorted(everyone) => vec![Block::Everyone {
                count: everyone.len(),
            }],
            _ => vec![Block::Loading],
        }
    }

    /// The rows of `block` on `account`: none when folded, or while no watch is for it.
    pub(crate) fn rows(
        &self,
        block: Block,
        account: AccountId,
    ) -> Option<&Vector<Arc<ListedMember>>> {
        if self.watched() != Some(account) {
            return None;
        }
        let groups = self.listing.as_ref()?;
        match (block, &groups.listing) {
            (Block::Group { folded: true, .. }, _) => None,
            (Block::Group { group, .. }, MemberListing::Grouped { online, offline }) => {
                Some(match group {
                    MemberGroup::Online => online,
                    MemberGroup::Offline => offline,
                })
            }
            (Block::Everyone { .. }, MemberListing::Unsorted(everyone)) => Some(everyone),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use papo_sdk::{AccountId, Generation, ServerAddress, Uuid};
    use papo_sdk_ui::{MemberGroups, MemberListing};

    use super::{MembersPane, WIDE_WINDOW_PT};

    fn account(n: u128) -> AccountId {
        AccountId::new(
            ServerAddress::parse("https://lumen.example.invalid")
                .unwrap()
                .id(),
            Uuid::from_u128(n),
        )
    }

    #[test]
    fn a_post_of_an_earlier_watch_is_dropped() {
        let mut pane = MembersPane::default();
        let groups = || {
            Arc::new(MemberGroups {
                generation: Generation::for_test(1),
                listing: MemberListing::Loading,
            })
        };
        let (first, _stop_first) = pane.watch(account(1));
        let (second, _stop_second) = pane.watch(account(2));
        assert!(
            !pane.posted(account(1), first, groups()),
            "another account's"
        );
        assert!(
            !pane.posted(account(2), first, groups()),
            "an earlier ticket"
        );
        assert!(pane.posted(account(2), second, groups()));
        assert!(pane.unwatch());
        assert!(
            !pane.posted(account(2), second, groups()),
            "a stopped watch's"
        );
        assert_eq!(pane.blocks("lumen", account(2)), Vec::new());
    }

    #[test]
    fn a_watch_that_ends_waits_for_its_account_and_shows_placeholders_meanwhile() {
        let mut pane = MembersPane::default();
        let (ticket, _stop) = pane.watch(account(1));
        assert_eq!(pane.blocks("lumen", account(1)), [super::Block::Loading]);
        assert_eq!(
            pane.blocks("lumen", account(2)),
            Vec::new(),
            "another account's"
        );
        assert!(pane.ended(account(1), ticket));
        assert_eq!(pane.watched(), None);
        assert!(pane.stalled(account(1)));
        pane.account_moved(account(1));
        assert!(!pane.stalled(account(1)));
    }

    #[test]
    fn a_wide_window_docks_the_pane_at_first_and_keeps_the_choice() {
        let mut pane = MembersPane::default();
        assert!(
            !pane.docked_shown(),
            "nothing before the window is measured"
        );
        assert!(pane.measured(WIDE_WINDOW_PT + 200.0));
        assert!(pane.docked_shown(), "shown at first on a wide window");
        pane.toggle("lumen");
        assert!(!pane.docked_shown());
        assert!(pane.measured(WIDE_WINDOW_PT - 1.0));
        assert!(
            !pane.sheet_shown(),
            "a narrow window starts without the sheet"
        );
        pane.toggle("lumen");
        assert!(pane.sheet_shown());
        assert!(
            !pane.left_for(Some("lumen")),
            "another channel of the same server"
        );
        assert!(pane.left_for(Some("asilo")), "another server closes it");
        pane.toggle("lumen");
        assert!(pane.measured(WIDE_WINDOW_PT));
        assert!(!pane.sheet_shown(), "the sheet gives way");
        assert!(!pane.docked_shown(), "the window's choice stands");
    }
}
