//! The shell's side of sharing a screen (`docs/design.md` §17.2): Share screen opens the
//! `ScreenCast` portal's own picker (Papo draws nothing before it); the screen picked is shared
//! with the call the press was made in, and only that call; Stop sharing stops it. A share also
//! ends when the system closes its session (the desktop's own stop, a revoked capture), when its
//! call ends (the SDK lets go of the screen, which closes the session) and when it fails.
//!
//! One picker at a time for the call on screen. A picker is given up when another opens for
//! another call, when Stop sharing is pressed, and when its call ends or another takes its place:
//! its portal dialog closes, and an answer that still comes shares nothing (its session closes).
//! Closing the picker says nothing. Owns these transitions; the portal is `screencast_portal`'s,
//! the call's share the SDK's.

use std::sync::Arc;

use papo_sdk::{AccountId, CallAttemptId};
use rune::Tx;

use super::Shell;
use crate::call::CallNotice;
use crate::call::control::{Command, SharedScreen};
use crate::screencast_portal::{self, Closing, ScreenChoice};

/// The shares asked for from this window.
#[derive(Debug, Default)]
pub(crate) struct ScreenShares {
    /// The last picker's number.
    serial: u64,
    /// The picker open now, the call it was pressed in, and what gives it up when dropped.
    picking: Option<Picking>,
    /// The session last given to a call, and that call: the system closing an earlier session
    /// stops nothing.
    shared: Option<Picked>,
}

/// An open picker: given up (its portal choice abandoned) when this is dropped.
#[derive(Debug)]
struct Picking {
    picked: Picked,
    _abandon: tokio::sync::oneshot::Sender<()>,
}

/// A picker's number, and the call it was pressed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Picked {
    serial: u64,
    account: AccountId,
    attempt: CallAttemptId,
}

/// What a picker came to, ready for the call.
pub(in crate::shell) enum Pick {
    Screen(SharedScreen),
    Cancelled,
    Unreachable,
    Failed,
}

impl Shell {
    /// Share screen (the stage, the call card), or Stop sharing (the same controls while you
    /// share, and your share's card).
    pub(crate) fn call_share_pressed(&mut self) {
        let Some(active) = self.call.active() else {
            return;
        };
        let (account, attempt) = (active.account, active.attempt);
        if active.screen_share.is_some() {
            self.calls.screen.picking = None;
            self.calls.screen.shared = None;
            self.send_share(account, attempt, None);
            return;
        }
        let open_here = self.calls.screen.picking.as_ref().is_some_and(|picking| {
            picking.picked.account == account && picking.picked.attempt == attempt
        });
        if open_here {
            return;
        }
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let (serial, abandoned) = self.begin_pick(account, attempt);
        let updates = sdk.updates();
        // On the SDK's runtime: an open picker never holds the window or quitting up.
        sdk.run(move |_client| async move {
            let choice = match zbus::Connection::session().await {
                Ok(connection) => {
                    let abandoned = async {
                        // Given up, or its picker dropped: either way abandoned.
                        let _ = abandoned.await;
                    };
                    screencast_portal::choose(&connection, serial, abandoned).await
                }
                Err(error) => {
                    log::warn!("no session bus for the ScreenCast portal: {error}");
                    ScreenChoice::NoPortal
                }
            };
            let (pick, watch) = match choice {
                ScreenChoice::Chosen(session) => {
                    let (screen, watch) = shared_screen(*session);
                    (Pick::Screen(screen), Some(watch))
                }
                ScreenChoice::Cancelled => (Pick::Cancelled, None),
                ScreenChoice::NoPortal => (Pick::Unreachable, None),
                ScreenChoice::Failed => (Pick::Failed, None),
            };
            updates.send_tx(move |shell, tx| shell.screen_picked(serial, pick, tx));
            // Heard after the pick is posted (posts arrive in order), so a close already
            // waiting stops the share it started.
            if let Some((closing, let_go)) = watch {
                tokio::select! {
                    () = closing.closed() => updates.send_tx(move |shell, _tx| {
                        shell.screen_session_closed(serial)
                    }),
                    _ = let_go => {}
                }
            }
        });
    }

    /// A picker opens for `account`'s call `attempt`, giving up any other: its number, and what
    /// resolves once it is given up.
    pub(in crate::shell) fn begin_pick(
        &mut self,
        account: AccountId,
        attempt: CallAttemptId,
    ) -> (u64, tokio::sync::oneshot::Receiver<()>) {
        let serial = self.calls.screen.serial + 1;
        self.calls.screen.serial = serial;
        let (abandon, abandoned) = tokio::sync::oneshot::channel();
        self.calls.screen.picking = Some(Picking {
            picked: Picked {
                serial,
                account,
                attempt,
            },
            _abandon: abandon,
        });
        (serial, abandoned)
    }

    /// The client's call changed (another attempt, or none): a picker opened for an earlier one
    /// is given up.
    pub(in crate::shell) fn screen_call_moved(&mut self) {
        let current = self
            .call
            .active()
            .map(|active| (active.account, active.attempt));
        let stale = self.calls.screen.picking.as_ref().is_some_and(|picking| {
            current != Some((picking.picked.account, picking.picked.attempt))
        });
        if stale {
            self.calls.screen.picking = None;
        }
    }

    /// Picker `serial` answered: its screen goes to the call it was pressed in, if that call is
    /// still on and the picker wasn't given up; else it is let go, which closes its session.
    pub(in crate::shell) fn screen_picked(&mut self, serial: u64, pick: Pick, tx: &mut Tx) -> bool {
        let answered = self
            .calls
            .screen
            .picking
            .as_ref()
            .is_some_and(|picking| picking.picked.serial == serial);
        let Some(picked) = answered
            .then(|| self.calls.screen.picking.take())
            .flatten()
            .map(|picking| picking.picked)
        else {
            return false;
        };
        let same_call = self.call.active().is_some_and(|active| {
            active.account == picked.account && active.attempt == picked.attempt
        });
        if !same_call {
            return false;
        }
        match pick {
            Pick::Screen(screen) => {
                self.calls.screen.shared = Some(picked);
                self.send_share(picked.account, picked.attempt, Some(screen));
                false
            }
            Pick::Cancelled => false,
            Pick::Unreachable => {
                self.call_notice(CallNotice::ShareUnreachable, tx);
                true
            }
            Pick::Failed => {
                self.call_notice(CallNotice::ShareFailed, tx);
                true
            }
        }
    }

    /// The system closed session `serial`: if it was the last given to a call, that call's share
    /// stops (the SDK does nothing if it shares nothing; a call that is over is fenced off).
    pub(in crate::shell) fn screen_session_closed(&mut self, serial: u64) -> bool {
        let Some(shared) = self
            .calls
            .screen
            .shared
            .filter(|shared| shared.serial == serial)
        else {
            return false;
        };
        self.calls.screen.shared = None;
        self.send_share(shared.account, shared.attempt, None);
        false
    }

    /// Shares `screen` in `account`'s call `attempt`, or stops (`None`).
    fn send_share(&self, account: AccountId, attempt: CallAttemptId, screen: Option<SharedScreen>) {
        if let Some(commands) = &self.calls.commands {
            let _ = commands.send(Command::Share {
                account,
                attempt,
                screen,
            });
        }
    }
}

/// The picked session as the call takes it: a screen whose release closes the session on the
/// SDK's runtime (it must not block), and what hears the system close it until then.
fn shared_screen(
    session: screencast_portal::ScreenSession,
) -> (SharedScreen, (Closing, tokio::sync::oneshot::Receiver<()>)) {
    let (remote, node_id, closer, closing) = session.split();
    let runtime = tokio::runtime::Handle::current();
    let (released, let_go) = tokio::sync::oneshot::channel::<()>();
    let screen = papo_call::HostScreen::pipewire(remote, node_id, move || {
        let _ = released.send(());
        runtime.spawn(closer.close());
    });
    (SharedScreen(Arc::new(screen)), (closing, let_go))
}
