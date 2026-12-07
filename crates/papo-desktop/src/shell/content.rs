//! The shell's side of message content: what a press inside a message does
//! (open a link or ask first, reveal a spoiler), a code block's "Copied",
//! and Ctrl+A, which selects one message rather than the whole timeline.
//!
//! The content's look is `timeline::content`'s; the link policy and its
//! confirmation are `links`'.

use std::time::Duration;

use papo_sdk::Uuid;
use rune::{KeyEvent, Tx};

use super::Shell;
use crate::design::COPIED_FOR_S;
use crate::links::{self, Decision, Prompt};
use crate::menu::Placement;
use crate::timeline::content::Press;
use crate::timeline::content::copy::message_of;
use crate::timeline::{TimelineKey, rows};
use crate::trusted_domains::Trusted;

/// What the shell keeps for message content.
#[derive(Default)]
pub(crate) struct Content {
    /// The link waiting for the reader's answer.
    pub(crate) link: Option<Prompt>,
    pub(crate) trusted: Trusted,
    /// The message under the pointer, in its timeline: Ctrl+A selects it
    /// when no text is selected.
    hovered: Option<(TimelineKey, Uuid)>,
    /// The message the keyboard is on, in its timeline.
    focused: Option<(TimelineKey, Uuid)>,
}

impl Content {
    /// The messages of timeline `key` pointed at: the one under the pointer and the one the
    /// keyboard is on. With Animate GIFs and emoji off, their emoji play (§9, Emoji).
    pub(crate) fn pointed(&self, key: TimelineKey) -> impl Iterator<Item = Uuid> {
        [self.hovered, self.focused]
            .into_iter()
            .flatten()
            .filter(move |(at, _)| *at == key)
            .map(|(_, message)| message)
    }
}

impl Shell {
    /// A press inside message content.
    pub(crate) fn content_pressed_in(
        &mut self,
        key: TimelineKey,
        message: Uuid,
        press: Press,
        tx: &mut Tx,
    ) {
        if !self.tabs.is_shown(key) {
            return;
        }
        match press {
            Press::Url(url) => self.link_pressed(key, url, tx),
            Press::Spoiler(index) => {
                if let Some(open) = self.tabs.shown_mut() {
                    open.reveal(message, index);
                }
            }
            Press::Edited => {}
            Press::Person { user, .. } => {
                // A mention inside a dialog (the delete confirmation's
                // message) opens nothing under it.
                if self.popup_shown() {
                    return;
                }
                // Beside the mention, where Rune drew it; a press moves no
                // keyboard focus, so what had it gets it back.
                let Some(rect) = tx.link_rect() else {
                    return;
                };
                let trigger = tx
                    .focused()
                    .unwrap_or(crate::composer::COMPOSER_KEY)
                    .to_owned();
                self.open_card(key, user, Placement::BesideBox(rect), trigger, tx);
            }
        }
    }

    pub(super) fn link_pressed(&mut self, key: TimelineKey, url: String, tx: &mut Tx) {
        let server_host = self
            .nav
            .servers()
            .get(key.account.server())
            .and_then(|server| server.host.as_deref());
        let confirm = self.general.settings().confirm_links;
        match links::decide(&url, server_host, &self.content.trusted, confirm) {
            Decision::Open(address) => open(&address, tx),
            Decision::Ask { host } => {
                self.content.link = Some(Prompt {
                    url,
                    host,
                    always: false,
                });
            }
            Decision::Refuse => {}
        }
    }

    /// The confirmation's Cancel, or Escape.
    pub(crate) fn cancel_link(&mut self) {
        self.content.link = None;
    }

    /// The confirmation's Open: opens the link, and trusts its host when
    /// the box is ticked.
    pub(crate) fn confirm_link(&mut self, tx: &mut Tx) {
        let Some(prompt) = self.content.link.take() else {
            return;
        };
        if prompt.always {
            self.latest_rows.trusted = None;
        }
        if prompt.always
            && let Some(hosts) = self.content.trusted.add(prompt.host)
        {
            self.write_trusted(hosts, None, tx);
        }
        open(&prompt.url, tx);
    }

    /// The confirmation's "Always open links from {host}" box.
    pub(crate) fn toggle_trust_link(&mut self) {
        if let Some(prompt) = &mut self.content.link {
            prompt.always = !prompt.always;
        }
    }

    /// Code block `index` of `message` was copied: its Copy reads "Copied"
    /// for a moment.
    pub(crate) fn code_copied_in(
        &mut self,
        key: TimelineKey,
        message: Uuid,
        index: usize,
        tx: &mut Tx,
    ) {
        let until_s = tx.clock() + COPIED_FOR_S;
        if let Some(open) = self.tabs.shown_mut().filter(|open| open.key == key) {
            open.code_copied(message, index, until_s);
            tx.wake_after(Duration::from_secs_f64(COPIED_FOR_S));
        }
    }

    /// Ends a "Copied" whose moment is over. Returns whether one ended.
    pub(crate) fn end_copied(&mut self, clock_s: f64) -> bool {
        self.tabs
            .shown_mut()
            .is_some_and(|open| open.end_copied(clock_s))
    }

    /// The pointer entered or left `message`.
    pub(crate) fn message_hovered_in(&mut self, key: TimelineKey, message: Uuid, hovered: bool) {
        if !self.tabs.is_shown(key) {
            return;
        }
        point(&mut self.content.hovered, (key, message), hovered);
    }

    /// The shown timeline's messages pointed at, for its rows: their animated emoji play.
    pub(crate) fn pointed_messages(&self) -> [Option<Uuid>; 2] {
        let mut pointed = [None; 2];
        if let Some(open) = self.tabs.shown() {
            for (at, message) in pointed.iter_mut().zip(self.content.pointed(open.key)) {
                *at = Some(message);
            }
        }
        pointed
    }

    /// The keyboard came to or left `message`.
    pub(crate) fn message_focused_in(&mut self, key: TimelineKey, message: Uuid, focused: bool) {
        if !self.tabs.is_shown(key) {
            return;
        }
        point(&mut self.content.focused, (key, message), focused);
    }

    /// Ctrl+A in the timeline selects one message: the one holding the
    /// selection, else the one under the pointer; never the whole timeline.
    /// A selection elsewhere keeps its own Ctrl+A.
    pub(super) fn select_message_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let plain = !key.mods.shift && !key.mods.alt;
        let Some(shown) = self.tabs.shown().map(|open| open.key) else {
            return false;
        };
        if !key.is_command('a') || !plain {
            return false;
        }
        if self.popup_shown() {
            // A popup's own text keeps its Ctrl+A; without one the key is
            // spent, never selecting the timeline behind the popup.
            return tx.text_selection().is_none();
        }
        let message = match tx.text_selection() {
            Some(selection) => {
                let held = selection
                    .texts()
                    .iter()
                    .filter(|text| text.is_selected())
                    .find_map(|text| message_of(text.path()));
                let Some(message) = held else {
                    return false;
                };
                message
            }
            // Nothing under the pointer: the key is spent rather than
            // selecting every loaded message.
            None => match self.content.hovered {
                Some((key, message)) if key == shown => message,
                _ => return true,
            },
        };
        tx.select_all_text(rows::anchor_key(message));
        true
    }
}

impl Shell {
    /// Whether a popup is over the app, or the sidebar is open over the
    /// conversation (`sidebar`): either covers the rows and holds the app's
    /// keys.
    pub(super) fn popup_shown(&self) -> bool {
        self.popup_over_app() || self.sidebar_open()
    }

    /// Whether a popup is over the app: a menu, a confirmation (removing a
    /// server, opening a link, sending again, a question before quitting)
    /// or the server and account screens.
    pub(super) fn popup_over_app(&self) -> bool {
        let flow = matches!(&self.stage, super::Stage::Running { flow: Some(_), .. });
        flow || self.content.link.is_some()
            || self.nav.menu.is_some()
            || self.nav.removing.is_some()
            || self.resend.is_some()
            || self.deleting.is_some()
            || self.shortcuts_open
            || self.calls.presentation.viewer().is_some()
            || self.jump.is_some()
            || self.leaving.is_some()
            || self.leaving_call.is_some()
            || self.editor.is_some()
            || self.viewer.is_some()
            || self.settings.is_some()
            || self.players.store.viewer().is_some()
            || self.members().sheet_shown()
            || self.call_card_open()
            || self.picker.is_some()
    }
}

/// Opens `url` in the system's handler.
fn open(url: &str, tx: &mut Tx) {
    if let Err(error) = tx.open_url(url) {
        log::warn!("a link did not open: {error}");
    }
}

/// `at` takes `message` when `on`; it lets go of it when not, and keeps another.
fn point(at: &mut Option<(TimelineKey, Uuid)>, message: (TimelineKey, Uuid), on: bool) {
    if on {
        *at = Some(message);
    } else if *at == Some(message) {
        *at = None;
    }
}
