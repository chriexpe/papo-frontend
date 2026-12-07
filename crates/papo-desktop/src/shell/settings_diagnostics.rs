//! The shell's side of Settings › Diagnostics (`docs/design.md` §8): the
//! facts the page shows (the panel's server and its account's connection,
//! the media cache measured when the page opens), Reconnect, and Clear
//! media cache, which asks inside its row first.
//!
//! Owns these transitions; the measurements and the jobs are
//! `diagnostics`', the connection the live watch's (`live_watch`).

use rune::Tx;

use super::Shell;
use crate::settings::rows::DiagnosticsFacts;
use crate::settings::{RowId, Target};

impl Shell {
    /// The server the panel is about and its shown account: the selected
    /// server's, else the first server's with one.
    pub(crate) fn settings_subject(
        &self,
    ) -> Option<(
        &crate::server_list::ServerEntry,
        &crate::server_list::AccountEntry,
    )> {
        let servers = self.nav.servers();
        let in_order = servers.order().into_iter().filter_map(|id| servers.get(id));
        self.nav
            .selected()
            .into_iter()
            .chain(in_order)
            .find_map(|server| Some((server, server.account.as_ref()?)))
    }

    /// What Diagnostics shows now.
    pub(crate) fn diagnostics_facts(&self) -> DiagnosticsFacts {
        let panel = self.settings.as_ref();
        let subject = self.settings_subject();
        DiagnosticsFacts {
            server: subject.map(|(server, _)| server.name.clone()),
            link: subject
                .and_then(|(_, account)| self.activity.get(&account.id))
                .and_then(|activity| activity.link),
            storage_usage: panel.and_then(|panel| panel.storage_usage),
            provider_storage: panel.and_then(|panel| panel.provider_storage),
            clearing: panel.is_some_and(|panel| panel.clearing),
            asking: panel.and_then(|panel| panel.asking),
        }
    }

    /// Diagnostics opened: the media cache is measured.
    pub(crate) fn measure_media_cache(&mut self) {
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let observed = self
            .settings
            .as_ref()
            .and_then(|panel| panel.provider_storage);
        let ticket = self.diagnostics_requests.issue();
        sdk.request(
            ticket,
            |shell: &Shell| &shell.diagnostics_requests,
            |client| async move {
                let storage = tokio::task::spawn_blocking(|| {
                    let root = crate::profile_dir::profile_dir()?.join("web");
                    crate::web_view::site_storage::measure(&root)
                        .ok()
                        .map(|scan| scan.usage)
                });
                let (media, storage) =
                    tokio::join!(crate::diagnostics::storage_usage(client), storage);
                (media, storage.ok().flatten())
            },
            move |shell: &mut Shell, (bytes, storage)| {
                let Some(panel) = shell.settings.as_mut() else {
                    return false;
                };
                panel.storage_usage = bytes;
                // A native sweep may already have published a newer disk inventory.
                if panel.provider_storage == observed {
                    panel.provider_storage = storage;
                }
                true
            },
        );
    }

    /// A destructive row pressed: it asks its question.
    pub(crate) fn settings_ask(&mut self, row: RowId, tx: &mut Tx) {
        if let Some(panel) = self.settings.as_mut() {
            panel.asking = Some(row);
            tx.focus(format!("{}-cancel", row.key()), true);
        }
    }

    /// A destructive row's Cancel.
    pub(crate) fn settings_cancel_ask(&mut self) {
        if let Some(panel) = self.settings.as_mut() {
            panel.asking = None;
        }
    }

    /// An action row, or a destructive row's confirmation.
    pub(crate) fn settings_action(&mut self, row: RowId, tx: &mut Tx) {
        if self.server_action(row, tx) {
            return;
        }
        match row {
            RowId::Reconnect => {
                let (Some(sdk), Some((_, account))) = (self.sdk.clone(), self.settings_subject())
                else {
                    return;
                };
                let account = account.id;
                sdk.run(
                    move |client| async move { crate::diagnostics::reconnect(&client, account) },
                );
            }
            RowId::ClearCache => self.clear_media_cache(tx),
            RowId::SignOut => self.sign_out_subject(),
            RowId::SaveMediaTo => self.choose_media_folder(tx),
            RowId::ChannelNotifications => self.open_channel_notifications(tx),
            RowId::TestSound => self.play_test_sound(),
            _ => {}
        }
    }

    /// Clears the media cache, then shows what it measures afterwards.
    pub(crate) fn clear_media_cache(&mut self, tx: &mut Tx) {
        let (Some(sdk), Some(panel)) = (self.sdk.clone(), self.settings.as_mut()) else {
            return;
        };
        panel.asking = None;
        panel.clearing = true;
        tx.focus(RowId::ClearCache.key(), true);
        let ticket = self.clear_requests.issue();
        sdk.request(
            ticket,
            |shell: &Shell| &shell.clear_requests,
            crate::diagnostics::clear_media,
            |shell: &mut Shell, (cleared, bytes)| {
                let Some(panel) = shell.settings.as_mut() else {
                    return false;
                };
                panel.clearing = false;
                panel.storage_usage = bytes;
                // A failed clear says so under its row, with Try again.
                panel.saved(RowId::ClearCache, Target::ClearCache, cleared);
                true
            },
        );
    }
}
