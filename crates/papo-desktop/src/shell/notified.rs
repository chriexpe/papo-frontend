//! A click on a notification (`docs/design.md` §8): the message opens,
//! switching account, server and channel (or Direct) as needed. The target
//! is checked again on the account's current connection first, since a
//! reconnect may have come between the banner and the click; a message no
//! longer readable opens nothing.
//!
//! Owns the one click waiting for its account to show (a switch publishes
//! through the registry). Raising the window is `lib`'s, with the
//! notification server's activation token.

use rune::Tx;

use super::Shell;
use crate::notifier::Notified;
use crate::timeline::TimelineKey;

impl Shell {
    /// Notification `id` was clicked: what it opens is checked on the
    /// account's connection now, then opened. Returns whether the view
    /// changed.
    pub(crate) fn notification_clicked(&mut self, id: &str) -> bool {
        let Some(notified) = self.notified.get(id) else {
            return false;
        };
        let Some(sdk) = &self.sdk else {
            return false;
        };
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let current = client.session(notified.target.account).and_then(|session| {
                session
                    .notifications()
                    .current_target(&notified.target)
                    .map_err(|_| papo_sdk::ClientError::NotFound)
            });
            match current {
                Ok(target) => {
                    let notified = Notified { target, ..notified };
                    updates.send_tx(move |shell, tx| shell.open_notified(notified, tx));
                }
                Err(error) => log::debug!("a clicked notification opens nothing: {error}"),
            }
        });
        false
    }

    /// Opens `notified`: once its account is the one its server shows, else
    /// after switching to it (`notified_account_shown`).
    pub(super) fn open_notified(&mut self, notified: Notified, tx: &mut Tx) -> bool {
        // A click goes somewhere: a Go to still waiting for its account is dropped.
        self.calls.go_waiting = None;
        let account = notified.target.account;
        let Some(server) = self.nav.servers().get(account.server()) else {
            return false;
        };
        if server.account.as_ref().map(|shown| shown.id) != Some(account) {
            self.waiting_notified = Some(notified);
            if let Some(sdk) = &self.sdk {
                let updates = sdk.updates();
                sdk.run(move |client| async move {
                    if let Err(error) = client
                        .set_active_account(account.server(), Some(account))
                        .await
                    {
                        log::warn!("the account was not switched: {error}");
                        // Nothing will show it: the click opens nothing.
                        updates.send(move |shell| shell.forget_notified(account));
                    }
                });
            }
            return false;
        }
        self.waiting_notified = None;
        // The message opens in front of what covered the conversation.
        self.close_settings();
        self.nav.dismiss_overlays();
        let key = TimelineKey {
            account,
            channel: notified.target.channel,
        };
        if notified.direct {
            let row = self
                .direct
                .iter()
                .find(|row| row.id.account == account && row.id.channel == key.channel)
                .cloned();
            let Some(row) = row else {
                // Closed in Direct since: Direct shows, the conversation not.
                self.select_direct(tx);
                return true;
            };
            self.select_direct(tx);
            self.pick_dm(row, tx);
        } else {
            self.worked_outside();
            self.nav.select_server(account.server());
            self.nav.select_channel(&key.channel.to_string());
            self.sync_timeline(Some(tx));
        }
        // Closed once the message's conversation shows: its rows, not the covered ones, are the
        // next read report's.
        self.close_sidebar(tx);
        let cursor = notified.at.and_then(|at| at.to_cursor().ok());
        self.open_message(key, notified.target.message, cursor, false, tx);
        true
    }

    /// A click waiting for `account` to show opens nothing after all.
    fn forget_notified(&mut self, account: papo_sdk::AccountId) -> bool {
        if self
            .waiting_notified
            .as_ref()
            .is_some_and(|waiting| waiting.target.account == account)
        {
            self.waiting_notified = None;
        }
        false
    }

    /// The server list changed: a click that waited for its account to show
    /// opens now that it does. Returns whether the view changed.
    pub(super) fn notified_account_shown(&mut self, tx: &mut Tx) -> bool {
        let Some(waiting) = &self.waiting_notified else {
            return false;
        };
        let account = waiting.target.account;
        let shown = self
            .nav
            .servers()
            .get(account.server())
            .and_then(|server| server.account.as_ref())
            .is_some_and(|shown| shown.id == account);
        if !shown {
            return false;
        }
        let Some(notified) = self.waiting_notified.take() else {
            return false;
        };
        self.open_notified(notified, tx)
    }

    /// The channel this window shows its account while it has the keyboard
    /// and nothing covers it: that channel's messages do not notify (§8).
    /// None while the window is hidden, another app is in front, or a popup
    /// or the settings cover the conversation.
    fn seen_channel(&self) -> Option<TimelineKey> {
        if !self.window.shown() || !self.window.focused || self.popup_shown() {
            return None;
        }
        self.tabs.shown().map(|open| open.key)
    }

    /// Publishes the seen channel when it changed; `notifier::tell_seen`
    /// tells each account's session.
    pub(crate) fn sync_seen_channel(&mut self) {
        let seen = self.seen_channel();
        self.seen.send_if_modified(|current| {
            let changed = *current != seen;
            *current = seen;
            changed
        });
    }

    /// The window got or lost the keyboard.
    pub(crate) fn window_focus(&mut self, focused: bool, _tx: &mut Tx) {
        log::debug!("the window has the keyboard: {focused}");
        self.window.focused = focused;
        if !focused {
            // Keys pressed in Papo come up elsewhere, unheard.
            self.call_keys_lost();
        }
        self.sync_seen_channel();
    }
}
