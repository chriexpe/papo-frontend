//! The shell's side of the account switch: opening and closing the server
//! pill's accounts and Direct's (every server's), making one its server's
//! active account, and Add account.
//!
//! What the switch shows is `account_switch`'s; which account is active is
//! the SDK registry's. Switching asks the SDK and changes nothing here: the
//! registry's next snapshot moves the pill and the channel list, and each
//! account keeps its own session and cache.

use std::collections::HashMap;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
};

use papo_sdk::{AccountId, ClientError, ClientHandle, ServerId, Session};
use rune::Tx;

use super::Shell;
use crate::account_switch::{DIRECT_ACCOUNTS_KEY, account_key};
use crate::channel_pane::SWITCH_ACCOUNT_KEY;
use crate::sign_in::{Host, SignIn};

/// Each server's newest request can commit. The UI issues requests in input order before
/// dispatching to the independently scheduled bridge jobs.
#[derive(Default)]
pub(super) struct Selections(HashMap<ServerId, Weak<AtomicBool>>);

#[derive(Clone)]
pub(crate) struct Selection {
    current: Arc<AtomicBool>,
    writes: Arc<tokio::sync::Mutex<()>>,
}

impl Selections {
    fn issue(&mut self, server: ServerId, writes: Arc<tokio::sync::Mutex<()>>) -> Selection {
        self.0.retain(|_, previous| previous.strong_count() != 0);
        let current = Arc::new(AtomicBool::new(true));
        if let Some(previous) = self.0.insert(server, Arc::downgrade(&current))
            && let Some(previous) = previous.upgrade()
        {
            previous.store(false, Ordering::Release);
        }
        Selection { current, writes }
    }
}

impl Selection {
    pub(super) fn cancel(&self) {
        self.current.store(false, Ordering::Release);
    }

    pub(super) fn is_current(&self) -> bool {
        self.current.load(Ordering::Acquire)
    }

    pub(crate) async fn apply(
        &self,
        client: &ClientHandle,
        account: AccountId,
        session: Option<&Session>,
    ) -> Result<(), ClientError> {
        // Checking inside the same lane as the commit covers both a queued obsolete job
        // and an older write already in flight when the newer input arrived.
        let _write = self.writes.lock().await;
        if !self.is_current() {
            return Ok(());
        }
        if let Some(session) = session {
            session.make_active().await
        } else {
            client
                .set_active_account(account.server(), Some(account))
                .await
        }
    }
}

impl Shell {
    pub(crate) fn begin_sign_in_selection(&mut self, server: ServerId) -> Selection {
        self.cancel_notification_navigation();
        self.calls.go_waiting = None;
        self.select_account_intent(server)
    }

    pub(super) fn select_account_intent(&mut self, server: ServerId) -> Selection {
        self.account_selections
            .issue(server, Arc::clone(&self.registry_writes))
    }

    /// ⇄: opens the selected server's accounts, with the keyboard on the
    /// shown one, or closes them.
    pub(crate) fn toggle_accounts(&mut self, tx: &mut Tx) {
        if self.nav.accounts_open() {
            self.close_accounts();
            return;
        }
        let Some(server) = self.nav.selected() else {
            return;
        };
        let shown = server.account.as_ref().map(|account| account.id);
        self.nav.open_accounts();
        if let Some(shown) = shown {
            tx.focus(account_key(shown), false);
        }
    }

    /// Escape or a click outside.
    pub(crate) fn close_accounts(&mut self) {
        self.nav.close_accounts();
    }

    /// Direct's Accounts: every account on every server opens, with the
    /// keyboard on the first shown one, or closes.
    pub(crate) fn toggle_direct_accounts(&mut self, tx: &mut Tx) {
        if self.nav.direct_accounts_open() {
            self.close_accounts();
            return;
        }
        let first_shown = self
            .nav
            .servers()
            .servers
            .iter()
            .find_map(|server| server.account.as_ref().map(|account| account.id));
        self.nav.open_direct_accounts();
        if let Some(shown) = first_shown {
            tx.focus(account_key(shown), false);
        }
    }

    /// A row of either list: `account` becomes its server's active account,
    /// and one that is signed out gets its sign-in screen. The keyboard goes
    /// back to the button that opened the list.
    pub(crate) fn pick_account(&mut self, account: AccountId, tx: &mut Tx) {
        let from_direct = self.nav.direct_accounts_open();
        self.nav.close_accounts();
        tx.focus(
            if from_direct {
                DIRECT_ACCOUNTS_KEY
            } else {
                SWITCH_ACCOUNT_KEY
            },
            false,
        );
        if self.nav.servers().get(account.server()).is_none() {
            return;
        }
        self.cancel_notification_navigation();
        self.calls.go_waiting = None;
        let selection = self.select_account_intent(account.server());
        self.sign_in_again(account);
        if let Some(sdk) = &self.sdk {
            sdk.finish(move |client| async move {
                if let Err(error) = selection.apply(&client, account, None).await {
                    log::warn!("the account was not switched: {error}");
                }
            });
        }
    }

    /// Add account: the account screen for the selected server, in the
    /// popup. The account that signs in there becomes the active one.
    pub(crate) fn add_account(&mut self) {
        self.nav.close_accounts();
        let Some(server) = self.nav.selected().cloned() else {
            return;
        };
        if self.sign_in().is_some() {
            return;
        }
        let icon = self.icons.get(&server.id).cloned();
        let flow = SignIn::adding_account(Host::Popup, &server, icon, &mut self.fields);
        self.open_sign_in(flow, None);
    }
}
