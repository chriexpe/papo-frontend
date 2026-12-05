//! The server card from the shell's side (`docs/design.md` §8): opening it
//! from the server pill's body, the modes menu beside a channel's row, each
//! mode saved through the SDK's `update_channel_settings` (All channels:
//! one call per channel that differs, in order), Mark all as read through
//! `Session::mark_all_read`, Copy address and Remove server.
//!
//! Owns the card's call (`server_card::call`, one at a time, outliving the
//! card closing) and its "Copied". A row shows the mode the server
//! confirmed: it changes when the account's resources do.

use std::time::Duration;

use papo_sdk::operations::settings::UpdateChannelUserSettingRequest;
use papo_sdk::{AccountId, ServerId, Uuid};
use rune::Tx;

use super::Shell;
use crate::design::COPIED_FOR_S;
use crate::menu::{MenuAction, MenuItem, OpenMenu, Placement};
use crate::server_card::call::{CallId, CardCall, CardRow, Effect, Event, ModeTarget};
use crate::server_card::{CardFacts, all_channels_mode};
use crate::server_list::NotifyMode;
use crate::strings;

/// The card's own state; its server and channels are the navigation's.
#[derive(Default)]
pub(crate) struct CardState {
    /// When the address's "Copied" ends, on the window's clock.
    copied_until_s: Option<f64>,
    call: CardCall,
    /// The last call's number.
    calls: u64,
}

impl Shell {
    /// The server pill's body: its card opens, or closes while it shows.
    pub(crate) fn toggle_card(&mut self, tx: &mut Tx) {
        if self.nav.card_open() {
            self.close_card();
            tx.focus(crate::channel_pane::SERVER_BODY_KEY, false);
            return;
        }
        self.nav.open_card();
        tx.focus(crate::server_card::COPY_ADDRESS_KEY, false);
    }

    /// Escape, a click outside, or what the card did closes it.
    pub(crate) fn close_card(&mut self) {
        self.nav.close_card();
        self.card.copied_until_s = None;
        self.card.call.step(Event::Closed, &mut self.card.calls);
    }

    /// What the selected server's card shows beyond the server.
    pub(crate) fn card_facts(&self) -> CardFacts {
        let Some(server) = self.nav.selected() else {
            return CardFacts::default();
        };
        let online = server
            .account
            .as_ref()
            .and_then(|account| self.activity.get(&account.id))
            .and_then(|activity| activity.people.as_ref())
            .filter(|people| people.live)
            .map(|people| u64::try_from(people.presence.len()).unwrap_or(u64::MAX));
        CardFacts {
            online,
            address_copied: self.card.copied_until_s.is_some(),
            waiting: self.card.call.waiting(server.id).cloned(),
            failed: self.card.call.failed(server.id).cloned(),
            settings_allowed: self.server_settings_allowed(),
        }
    }

    /// The address's Copy: the server's address as saved, and "Copied" for
    /// a moment.
    pub(crate) fn copy_server_address(&mut self, tx: &mut Tx) {
        let Some(server) = self.nav.selected() else {
            return;
        };
        tx.copy(server.url.clone());
        self.card.copied_until_s = Some(tx.clock() + COPIED_FOR_S);
        tx.wake_after(Duration::from_secs_f64(COPIED_FOR_S));
    }

    /// Ends the address's "Copied" once its time is up; returns whether the
    /// view changed.
    pub(super) fn poll_card_copied(&mut self, clock_s: f64) -> bool {
        if self
            .card
            .copied_until_s
            .is_some_and(|until_s| until_s <= clock_s)
        {
            self.card.copied_until_s = None;
            return true;
        }
        false
    }

    /// A mode row's ›: the three modes, beside the row (`key`), the current
    /// one ticked. The card stays open under the menu.
    pub(crate) fn open_mode_menu(&mut self, target: &ModeTarget, key: &str) {
        let Some(server) = self.nav.selected() else {
            return;
        };
        let current = match target {
            ModeTarget::Channel(channel) => server
                .channels
                .iter()
                .find(|entry| entry.id == *channel)
                .and_then(|entry| entry.notify),
            ModeTarget::AllChannels => all_channels_mode(&server.channels),
        };
        let id = server.id;
        let items = NotifyMode::ALL
            .into_iter()
            .map(|mode| {
                MenuItem::plain(
                    &format!("{key}-{mode:?}"),
                    strings::notify_mode(mode),
                    MenuAction::NotifyMode {
                        server: id,
                        target: target.clone(),
                        mode,
                    },
                    false,
                )
                .with_radio(current == Some(mode))
            })
            .collect();
        self.nav.menu = Some(OpenMenu::new(
            Placement::Beside(key.to_owned()),
            key.to_owned(),
            items,
        ));
    }

    /// A mode picked from the menu: saved, the row waiting meanwhile. A pick
    /// that changes nothing, or comes while another call is in flight, is
    /// dropped.
    pub(crate) fn notify_mode_picked(
        &mut self,
        server: ServerId,
        target: ModeTarget,
        mode: NotifyMode,
    ) {
        let Some(entry) = self.nav.servers().get(server) else {
            return;
        };
        let Some(account) = entry.account.as_ref().map(|account| account.id) else {
            return;
        };
        let channels: Vec<Uuid> = entry
            .channels
            .iter()
            .filter(|channel| match &target {
                ModeTarget::Channel(id) => channel.id == *id,
                ModeTarget::AllChannels => true,
            })
            .filter(|channel| channel.notify != Some(mode))
            .filter_map(|channel| channel.id.parse().ok())
            .collect();
        if channels.is_empty() {
            return;
        }
        let Some(call) = self.start_card_call(server, CardRow::Mode(target)) else {
            return;
        };
        self.run_card_call(call, move |client| async move {
            save_modes(&client, account, &channels, mode).await
        });
    }

    /// Mark all as read: every channel of the server's shown account, then
    /// the card closes; on a failure it stays with the danger line.
    pub(crate) fn mark_server_read(&mut self) {
        let Some(server) = self.nav.selected() else {
            return;
        };
        let (id, Some(account)) = (server.id, server.account.as_ref().map(|account| account.id))
        else {
            return;
        };
        let Some(call) = self.start_card_call(id, CardRow::MarkRead) else {
            return;
        };
        self.run_card_call(call, move |client| async move {
            let marked = match client.session(account) {
                Ok(session) => session.mark_all_read().await.map(|_| ()),
                Err(error) => Err(error.into()),
            };
            if let Err(error) = &marked {
                log::warn!("a server's channels were not marked read: {error}");
            }
            marked.is_ok()
        });
    }

    /// The card's Remove server: the card gives way to the confirmation.
    pub(crate) fn remove_card_server(&mut self) {
        let Some(server) = self.nav.selected().map(|server| server.id) else {
            return;
        };
        self.close_card();
        self.nav.removing = Some(server);
    }

    /// Starts a call for `row` of `server`'s card: its number, or none while
    /// another call is in flight.
    fn start_card_call(&mut self, server: ServerId, row: CardRow) -> Option<CallId> {
        self.sdk.as_ref()?;
        match self
            .card
            .call
            .step(Event::Start { server, row }, &mut self.card.calls)
        {
            Effect::Run(id) => Some(id),
            _ => None,
        }
    }

    /// Runs call `id`'s `work` on the SDK runtime; its answer (whether it
    /// saved) comes back to the card.
    fn run_card_call<Work>(
        &mut self,
        id: CallId,
        work: impl FnOnce(papo_sdk::ClientHandle) -> Work + Send + 'static,
    ) where
        Work: Future<Output = bool> + Send + 'static,
    {
        let Some(sdk) = &self.sdk else {
            return;
        };
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let saved = work(client).await;
            updates.send(move |shell| shell.card_call_answered(id, saved));
        });
    }

    /// Call `id` answered: its row stops waiting, and shows its line if it
    /// failed; a Mark all as read that saved closes its own card, if it
    /// still shows. Returns whether the view changed.
    fn card_call_answered(&mut self, id: CallId, saved: bool) -> bool {
        match self
            .card
            .call
            .step(Event::Answered { id, saved }, &mut self.card.calls)
        {
            Effect::Answered {
                server,
                row: CardRow::MarkRead,
                saved: true,
            } if self.nav.card_open()
                && self.nav.selected().map(|shown| shown.id) == Some(server) =>
            {
                self.close_card();
                true
            }
            Effect::Answered { .. } => true,
            Effect::Run(_) | Effect::Nothing => false,
        }
    }
}

/// Saves `mode` on each of `channels` in order, stopping at the first that
/// fails; returns whether all were saved.
async fn save_modes(
    client: &papo_sdk::ClientHandle,
    account: AccountId,
    channels: &[Uuid],
    mode: NotifyMode,
) -> bool {
    let Ok(session) = client.session(account) else {
        return false;
    };
    for channel in channels {
        let request = UpdateChannelUserSettingRequest {
            notification_settings: mode.backend().as_str().to_owned(),
        };
        if let Err(error) = session
            .operations()
            .update_channel_settings(*channel, request)
            .await
        {
            log::warn!("a channel's notification mode was not saved: {error}");
            return false;
        }
    }
    true
}
