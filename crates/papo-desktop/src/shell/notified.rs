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

pub(super) struct Click {
    notified: Notified,
    owner: Option<papo_sdk::Session>,
    ticket: crate::sdk_bridge::Ticket,
    waiting_for_editor: bool,
    selection: Option<super::accounts::Selection>,
}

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
        if let Some(previous) = self
            .waiting_notified
            .take()
            .and_then(|click| click.selection)
        {
            previous.cancel();
        }
        let ticket = self.notification_requests.issue();
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            if let Ok(session) = client.session(notified.target.account) {
                let click = Click {
                    notified,
                    owner: Some(session),
                    ticket,
                    waiting_for_editor: false,
                    selection: None,
                };
                updates.send_tx(move |shell, tx| shell.apply_notification(click, tx));
            }
        });
        false
    }

    /// Opens `notified`: once its account is the one its server shows, else
    /// after switching to it (`notified_account_shown`).
    #[cfg(test)]
    pub(super) fn open_notified(&mut self, notified: Notified, tx: &mut Tx) -> bool {
        let ticket = self.notification_requests.issue();
        self.apply_notification(
            Click {
                notified,
                owner: None,
                ticket,
                waiting_for_editor: false,
                selection: None,
            },
            tx,
        )
    }

    fn apply_notification(&mut self, mut click: Click, tx: &mut Tx) -> bool {
        if !self.notification_requests.is_current(click.ticket) {
            return false;
        }
        if let Some(owner) = &click.owner {
            let Ok(current) = owner.notifications().current_target(&click.notified.target) else {
                return false;
            };
            click.notified.target = current;
        }
        // Switching even the shown account can retire the draft behind its open editor.
        if self.editor.is_some() {
            click.waiting_for_editor = true;
            self.waiting_notified = Some(click);
            return false;
        }
        click.waiting_for_editor = false;
        // A click goes somewhere: a Go to still waiting for its account is dropped.
        self.calls.go_waiting = None;
        let account = click.notified.target.account;
        let Some(server) = self.nav.servers().get(account.server()) else {
            return false;
        };
        let shown = server
            .account
            .as_ref()
            .is_some_and(|shown| shown.id == account);
        if let Some(selection) = &click.selection {
            if !selection.is_current() {
                return false;
            }
        } else {
            let selection = self.select_account_intent(account.server());
            click.selection = Some(selection.clone());
            if let Some(sdk) = &self.sdk {
                let updates = sdk.updates();
                let ticket = click.ticket;
                let owner = click.owner.clone();
                sdk.finish(move |client| async move {
                    if let Err(error) = selection.apply(&client, account, owner.as_ref()).await {
                        log::warn!("the account was not switched: {error}");
                        updates.send(move |shell| {
                            if shell.notification_requests.is_current(ticket) {
                                shell.waiting_notified = None;
                            }
                            false
                        });
                    }
                });
            }
        }
        if !shown {
            self.waiting_notified = Some(click);
            return false;
        }
        let dm = if click.notified.direct {
            let target = &click.notified.target;
            let row = self.direct.iter().find(|row| {
                row.id.account == account
                    && row.id.channel == target.channel
                    && row.generation == target.generation
            });
            let Some(row) = row else {
                // Registry selection and Direct's corresponding list arrive independently.
                self.waiting_notified = Some(click);
                return false;
            };
            Some(row.clone())
        } else {
            None
        };
        let notified = click.notified;
        // The message opens in front of what covered the conversation.
        self.close_settings();
        self.close_viewer(tx);
        self.close_player_viewer(tx);
        self.close_call_viewer(tx);
        self.close_members_sheet(tx);
        self.close_call_card();
        self.drop_emoji_picker();
        self.close_jump();
        self.close_shortcuts();
        self.cancel_link();
        self.cancel_resend();
        self.cancel_delete();
        self.nav.dismiss_overlays();
        let key = TimelineKey {
            account,
            channel: notified.target.channel,
        };
        if let Some(row) = dm {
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

    /// Retries a deferred click once the editor has settled its changes.
    pub(super) fn notification_after_editor(&mut self, tx: &mut Tx) -> bool {
        if self.editor.is_some() {
            return false;
        }
        let waiting = self
            .waiting_notified
            .take_if(|click| click.waiting_for_editor);
        waiting.is_some_and(|click| self.apply_notification(click, tx))
    }

    /// A newer navigation supersedes both a posted click and one waiting for its account.
    pub(super) fn cancel_notification_navigation(&mut self) {
        self.notification_requests.issue();
        if let Some(previous) = self
            .waiting_notified
            .take()
            .and_then(|click| click.selection)
        {
            previous.cancel();
        }
    }

    /// The server list changed: a click that waited for its account to show
    /// opens now that it does. Returns whether the view changed.
    pub(super) fn notified_account_shown(&mut self, tx: &mut Tx) -> bool {
        let Some(waiting) = &self.waiting_notified else {
            return false;
        };
        let account = waiting.notified.target.account;
        if waiting
            .owner
            .as_ref()
            .is_some_and(papo_sdk::Session::is_closed)
            || self
                .nav
                .servers()
                .get(account.server())
                .is_none_or(|server| !server.accounts.iter().any(|saved| saved.id == account))
        {
            self.waiting_notified = None;
            return false;
        }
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
        self.apply_notification(notified, tx)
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
