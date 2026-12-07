//! The call card's way back to the call (`docs/design.md` §17.3, Go to {channel}): the call's
//! channel opens, on its own server and account. When another account shows on that server,
//! that server switches to the call's account first, as a notification's click does
//! (`notified`), and the channel opens once the switch shows. The call is neither left nor
//! joined again: which account a server shows is the registry's, and the call is the client's.
//!
//! Owns the press and the one Go to waiting for its account; the card is `call_card`'s.

use papo_sdk::{AccountId, Uuid};
use rune::Tx;

use super::Shell;

impl Shell {
    /// Go to {channel} on the card: the call's channel opens, after its account is shown if
    /// another one shows on its server.
    pub(crate) fn call_card_go_pressed(&mut self, tx: &mut Tx) {
        let Some((account, channel)) = self.call.active().map(|a| (a.account, a.channel)) else {
            return;
        };
        self.close_call_card();
        self.worked_outside();
        self.awaited_dm = None;
        self.cancel_notification_navigation();
        let selection = self.select_account_intent(account.server());
        self.calls.go_waiting = None;
        if self.call_reachable(account) {
            self.open_call_channel(account, channel, tx);
        } else {
            self.calls.go_waiting = Some((account, channel));
        }
        if let Some(sdk) = &self.sdk {
            let updates = sdk.updates();
            sdk.finish(move |client| async move {
                if let Err(error) = selection.apply(&client, account, None).await {
                    log::warn!("the call's account was not shown: {error}");
                    updates
                        .send(move |shell| selection.is_current() && shell.forget_call_go(account));
                }
            });
        }
    }

    /// Whether `account`'s channels are the ones its server shows, so its call's channel is
    /// one press away.
    pub(super) fn call_reachable(&self, account: AccountId) -> bool {
        self.nav
            .servers()
            .get(account.server())
            .and_then(|server| server.account.as_ref())
            .is_some_and(|shown| shown.id == account)
    }

    /// The server list changed: a Go to waiting for its account opens the call's channel once
    /// that account shows.
    pub(super) fn call_go_account_shown(&mut self, tx: &mut Tx) {
        let Some((account, channel)) = self.calls.go_waiting else {
            return;
        };
        if !self.call_reachable(account) {
            return;
        }
        self.calls.go_waiting = None;
        // The call may have ended meanwhile: its channel still opens, as pressed.
        self.open_call_channel(account, channel, tx);
    }

    /// A Go to waiting for `account` opens nothing after all.
    fn forget_call_go(&mut self, account: AccountId) -> bool {
        if self
            .calls
            .go_waiting
            .is_some_and(|(waiting, _)| waiting == account)
        {
            self.calls.go_waiting = None;
        }
        false
    }

    fn open_call_channel(&mut self, account: AccountId, channel: Uuid, tx: &mut Tx) {
        self.nav.select_server(account.server());
        self.nav.select_channel(&channel.to_string());
        self.sync_timeline(Some(tx));
        // Opening a channel folds an open sidebar back (§3), once the channel shows.
        self.close_sidebar(tx);
    }
}
