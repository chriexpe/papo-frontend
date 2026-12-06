//! The shell's side of the sidebar (`docs/design.md` §3, Narrow windows): the window's width
//! folding it, Ctrl+\ (⌘\ on macOS) folding or docking it by choice, the folded pill opening it
//! over the conversation, and what closes it again: picking a channel or a direct
//! conversation, a press on the dimmed conversation, or Escape. Picking a server, or Direct,
//! keeps it open.
//!
//! The sidebar comes and goes in an instant commit: a fade would draw its panes, and the glass
//! pills on them, in an offscreen layer where the lens has no backdrop and shows black.
//!
//! While it is open it covers the conversation like a popup (`popup_shown`): no read reports,
//! and the app's keys wait. Where the call's controls show follows from it too
//! (`call_pill`): above your account only while the sidebar docks.
//!
//! The rules are `sidebar`'s, the choice is kept in `layout_prefs`, the views are
//! `sidebar_view`'s.

use rune::{KeyEvent, Tx};

use super::Shell;
use super::sidebar_view::OPENER_KEY;
use crate::channel_pane::channel_key;
use crate::layout_prefs::LayoutChoice;
use crate::rail::{ADD_KEY, DIRECT_KEY, tile_key};
use crate::sidebar::{KeyAction, Shown};

impl Shell {
    /// What shows of the sidebar now.
    pub(crate) fn sidebar_shown(&self) -> Shown {
        self.sidebar.shown(self.layout.sidebar_folded())
    }

    /// Whether the folded pill shows only its icon.
    pub(super) fn sidebar_compact(&self) -> bool {
        self.sidebar.compact()
    }

    /// The window is `width_pt` wide. Returns whether that changed the view.
    pub(crate) fn sidebar_measured(&mut self, width_pt: f32, tx: &mut Tx) -> bool {
        let before = self.sidebar_shown();
        if !self
            .sidebar
            .measured(width_pt, self.layout.sidebar_folded())
        {
            return false;
        }
        self.sidebar_moved(before, tx);
        true
    }

    /// The keyboard came into the docked sidebar, or left it.
    pub(crate) fn sidebar_focus_moved(&mut self, within: bool) {
        self.sidebar.focus_moved(within);
    }

    /// Ctrl+\ (⌘\ on macOS), Papo's key from anywhere outside a popup: on a wide window it
    /// folds or docks the sidebar by choice, remembered; on a narrow one, where it can't dock,
    /// it opens the sidebar over the conversation or closes it. Returns whether it was the key.
    pub(super) fn sidebar_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let mods = key.mods;
        let primary = (mods.cmd || mods.ctrl) && !mods.alt && !mods.shift && !mods.logo;
        if !primary || !key.is_command('\\') {
            return false;
        }
        // What grew from a pill, a popup, or a panel over the conversation keeps the keyboard.
        let held = self.popup_over_app()
            || self.nav.accounts_open()
            || self.nav.direct_accounts_open()
            || self.nav.card_open()
            || self.settings.is_some()
            || self.call_card_open()
            || self.members().sheet_shown();
        if held {
            return false;
        }
        match self.sidebar.key_action(self.layout.sidebar_folded()) {
            KeyAction::Choose { folded } => self.choose_sidebar(folded, tx),
            KeyAction::Open(true) => self.open_sidebar(tx),
            KeyAction::Open(false) => self.close_sidebar(tx),
        }
        true
    }

    /// The folded pill: the sidebar opens over the conversation.
    pub(crate) fn sidebar_pill_pressed(&mut self, tx: &mut Tx) {
        self.open_sidebar(tx);
    }

    /// Escape, a press on the dimmed conversation, or a channel opened from outside it (a
    /// notification, Go to the call): the open sidebar folds back, and the keyboard returns to
    /// its pill (the overlay's `focus_return`) unless the change asks for it elsewhere.
    pub(crate) fn close_sidebar(&mut self, tx: &mut Tx) {
        if self.sidebar.close() {
            tx.instant();
            self.sidebar_uncovered();
        }
    }

    /// A channel or a direct conversation was picked: an open sidebar folds back, and the
    /// conversation takes the keyboard when it can be written in, as a jump's pick does (its
    /// field once its draft is read; the field's own focus wins over the pill's).
    pub(super) fn sidebar_navigated(&mut self, tx: &mut Tx) {
        if !self.sidebar.close() {
            return;
        }
        tx.instant();
        self.sidebar_uncovered();
        let writable = self.composer.shown().is_some() && self.picked_dm_access().is_none();
        if writable {
            self.composer.focus();
        }
    }

    /// Whether the sidebar is open over the conversation.
    pub(super) fn sidebar_open(&self) -> bool {
        self.sidebar_shown() == Shown::Open
    }

    fn open_sidebar(&mut self, tx: &mut Tx) {
        if !self.sidebar.open(self.layout.sidebar_folded()) {
            return;
        }
        tx.instant();
        // Like any popup, it closes what grew from the header.
        self.worked_outside();
        self.sync_seen_channel();
        self.focus_in_sidebar(tx);
    }

    /// The person folded the sidebar on a wide window, or docked it again.
    fn choose_sidebar(&mut self, folded: bool, tx: &mut Tx) {
        let before = self.sidebar_shown();
        if let Some(write) = self.layout.set_sidebar_folded(folded) {
            self.write_layout(LayoutChoice::SidebarFolded, write, tx);
        }
        self.sidebar.chosen(folded);
        self.sidebar_moved(before, tx);
    }

    /// What follows the sidebar's showing from `before` to now, by the window's width or by
    /// choice:
    /// - it comes and goes at once (the glass pills on it never fade in a layer);
    /// - the call's controls move between above the account and the header;
    /// - folding closes what grew from its pills (the accounts, the server card), which would
    ///   otherwise hold the keyboard unseen, and takes the keyboard to the pill if it was in
    ///   the sidebar (elsewhere, it stays);
    /// - docking the open sidebar keeps the keyboard in it;
    /// - a sidebar that closed uncovers the conversation.
    fn sidebar_moved(&mut self, before: Shown, tx: &mut Tx) {
        let now = self.sidebar_shown();
        if now == before {
            return;
        }
        tx.instant();
        if (before == Shown::Docked) != (now == Shown::Docked) {
            self.call_place_moved(tx);
        }
        if now == Shown::Folded {
            self.nav.sidebar_folded();
        }
        if before == Shown::Docked && self.sidebar.take_focus_within() {
            tx.focus(OPENER_KEY, tx.focus_visible());
        }
        if before == Shown::Open && now == Shown::Docked {
            self.focus_in_sidebar(tx);
        }
        if before == Shown::Open {
            self.sidebar_uncovered();
        }
    }

    /// The keyboard lands where the sidebar's own Tab stop is, brought into its list's view
    /// (the lists build only the rows on screen).
    fn focus_in_sidebar(&self, tx: &mut Tx) {
        let target = self.sidebar_focus_target();
        tx.scroll_into_view(target.clone());
        tx.focus(target, tx.focus_visible() || tx.by_keys());
    }

    /// The conversation shows again: its read report and its seen state go out.
    fn sidebar_uncovered(&mut self) {
        self.report_reading();
        self.sync_seen_channel();
    }

    /// The sidebar's own Tab stop: the shown channel's row, the picked conversation's, else the
    /// selected tile in the rail.
    fn sidebar_focus_target(&self) -> String {
        if let Some(picked) = self.nav.picked_dm() {
            return crate::direct_pane::dm_row_key(picked);
        }
        if self.nav.direct_shown() {
            return DIRECT_KEY.to_owned();
        }
        if let Some(channel) = self.nav.selected_channel() {
            return channel_key(channel);
        }
        self.nav
            .selected()
            .map_or_else(|| ADD_KEY.to_owned(), |server| tile_key(server.id))
    }
}
