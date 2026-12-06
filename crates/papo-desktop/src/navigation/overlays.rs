//! What grows over the panes from the server pill and Direct's pill (the
//! server's accounts, its card, Direct's accounts), and clearing every
//! overlay when a screen opens over them: at most one shows.
//!
//! Owns only these switches; drawing them is `account_switch`'s and
//! `server_card`'s.

use super::Navigation;

impl Navigation {
    /// Whether the selected server's accounts are open.
    pub(crate) fn accounts_open(&self) -> bool {
        self.accounts.is_some() && self.accounts == self.selected
    }

    /// Opens the selected server's accounts, closing the other overlays.
    pub(crate) fn open_accounts(&mut self) {
        self.dismiss_overlays();
        self.accounts = self.selected;
    }

    /// Whether the selected server's card is open.
    pub(crate) fn card_open(&self) -> bool {
        self.card.is_some() && self.card == self.selected && !self.direct
    }

    /// Opens the selected server's card, closing the other overlays.
    pub(crate) fn open_card(&mut self) {
        self.dismiss_overlays();
        self.card = self.selected;
    }

    pub(crate) fn close_card(&mut self) {
        self.card = None;
    }

    pub(crate) fn close_accounts(&mut self) {
        self.accounts = None;
        self.direct_accounts = false;
    }

    /// Whether Direct's accounts are open.
    pub(crate) fn direct_accounts_open(&self) -> bool {
        self.direct_accounts && self.direct_shown()
    }

    /// Opens Direct's accounts, closing the other overlays.
    pub(crate) fn open_direct_accounts(&mut self) {
        self.dismiss_overlays();
        self.direct_accounts = true;
    }

    /// The sidebar folded: what grew from its pills (the accounts, the server card) and a tile
    /// being dragged go with it. Menus and the remove confirmation are the shell's.
    pub(crate) fn sidebar_folded(&mut self) {
        self.drag = None;
        self.accounts = None;
        self.card = None;
        self.direct_accounts = false;
    }

    /// Clears what a newly opened screen covers: a drag, the menu and the
    /// remove confirmation.
    pub(crate) fn dismiss_overlays(&mut self) {
        self.drag = None;
        self.menu = None;
        self.accounts = None;
        self.card = None;
        self.direct_accounts = false;
        self.removing = None;
    }
}
