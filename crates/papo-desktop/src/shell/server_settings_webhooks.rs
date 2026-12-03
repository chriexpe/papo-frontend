//! What Server settings › Webhooks does (`docs/design.md` §8): New webhook's form, a webhook's
//! display name and image, Revoke, and Copy on a new webhook's address and token.
//!
//! The token: the backend answers a webhook's creation with it, once. It goes from that answer
//! to the panel that sent it, shows on the webhook's page until the page is left, and is copied
//! only when Copy is pressed. It is never kept, logged or written by `Debug`.
//!
//! Owns these transitions; the reads are `server_settings_webhook_reads`', the rows
//! `settings::rows::server_webhooks`', the calls `server_settings_send`'s.

use papo_sdk::operations::webhooks::{CreateWebhookRequest, UpdateWebhookIdentityRequest};
use papo_sdk::{AccountId, ChannelKind, Uuid};
use rune::Tx;

use super::server_settings_choices::ServerChoice;
use super::server_settings_webhook_reads::facts_of;
use super::{SettingChoice, Shell};
use crate::image_editor::state::Use;
use crate::menu::{MenuAction, MenuItem};
use crate::settings::rows::server::{ServerFacts, WebhookFacts, WebhookList};
use crate::settings::rows::server_webhooks::post_url;
use crate::settings::scope::{MadeWebhook, WebhookTarget, WebhookToken};
use crate::settings::{PageId, ProfilePicture, RowId, ServerTarget};
use crate::strings;

impl Shell {
    /// New webhook's Channel menu, and a webhook's Image menu; none for another row.
    pub(super) fn webhook_choice_items(
        &self,
        row: RowId,
        facts: &ServerFacts,
    ) -> Option<Vec<MenuItem>> {
        match row {
            RowId::NewWebhookChannel => {
                let (_, current) = facts.new_webhook;
                let channels = facts.channels.iter().filter(|channel| {
                    matches!(channel.kind, ChannelKind::Text | ChannelKind::Voice)
                });
                Some(
                    channels
                        .map(|channel| {
                            MenuItem::plain(
                                &format!("server-webhook-channel-{}", channel.id),
                                facts.channel_label(Some(channel.id)),
                                MenuAction::Setting(SettingChoice::Server(
                                    ServerChoice::WebhookChannel(channel.id),
                                )),
                                false,
                            )
                            .with_radio(current == Some(channel.id))
                        })
                        .collect(),
                )
            }
            RowId::WebhookImage => {
                let mut items = vec![MenuItem::plain(
                    "settings-picture-change-WebhookImage",
                    strings::settings_image_change(),
                    MenuAction::Setting(SettingChoice::ChangePicture(Use::WebhookImage)),
                    false,
                )];
                if self.webhook_picture().is_some() {
                    items.push(MenuItem::plain(
                        "settings-picture-remove-webhook",
                        strings::settings_image_remove(),
                        MenuAction::Setting(SettingChoice::Server(
                            ServerChoice::RemoveWebhookImage,
                        )),
                        false,
                    ));
                }
                Some(items)
            }
            _ => None,
        }
    }

    /// A webhook menu's pick.
    pub(super) fn webhook_chosen(&mut self, choice: ServerChoice) {
        match choice {
            ServerChoice::WebhookChannel(channel) => {
                if let Some(panel) = self.settings.as_mut() {
                    panel.new_webhook.channel = Some(channel);
                }
            }
            ServerChoice::RemoveWebhookImage => {
                if let Some(webhook) = self.open_webhook() {
                    self.server_send(
                        RowId::WebhookImage,
                        ServerTarget::Webhook(WebhookTarget::RemoveImage(webhook)),
                    );
                }
            }
            _ => {}
        }
    }

    /// The server's webhooks as a read would post them: the tests.
    #[cfg(test)]
    pub(crate) fn webhooks_for_test(&mut self, list: Vec<WebhookFacts>) {
        if let Some(watch) = self.server_admin.as_mut() {
            watch.webhooks.list = WebhookList::Ready(list.into());
        }
        self.fit_server_page();
    }

    /// A webhook made, as its creation's answer would come: the tests.
    #[cfg(test)]
    pub(crate) fn webhook_made_for_test(&mut self, webhook: WebhookFacts, token: &str) {
        let target = ServerTarget::Webhook(WebhookTarget::Create {
            channel: webhook.channel.unwrap_or_default(),
            name: webhook.name.clone(),
        });
        self.webhook_answered(&target, Some((webhook, WebhookToken(token.to_owned()))));
    }

    /// The webhook whose page shows.
    fn open_webhook(&self) -> Option<Uuid> {
        match self.settings.as_ref()?.page() {
            PageId::ServerWebhook(webhook) => Some(webhook),
            _ => None,
        }
    }

    /// The editor's Save on the open webhook's image.
    pub(super) fn webhook_picture_ready(&mut self, picture: ProfilePicture) {
        if let Some(webhook) = self.open_webhook() {
            self.server_send(
                RowId::WebhookImage,
                ServerTarget::Webhook(WebhookTarget::Image { webhook, picture }),
            );
        }
    }

    /// A webhook text row saved; returns whether `row` was one.
    pub(super) fn webhook_text_saved(&mut self, row: RowId, text: String) -> bool {
        match row {
            RowId::NewWebhookName => {
                if let Some(panel) = self.settings.as_mut() {
                    panel.new_webhook.name = rune::TextEdit::new(text);
                }
            }
            RowId::WebhookDisplayName(webhook) => {
                self.server_send(
                    row,
                    ServerTarget::Webhook(WebhookTarget::DisplayName {
                        webhook,
                        name: text,
                    }),
                );
            }
            _ => return false,
        }
        true
    }

    /// A Webhooks action row (Create webhook, Try again, Revoke's confirmation); returns
    /// whether `row` was one.
    pub(super) fn webhook_action(&mut self, row: RowId, tx: &mut Tx) -> bool {
        match row {
            RowId::NewWebhookCreate => {
                let Some(panel) = self.settings.as_ref() else {
                    return true;
                };
                let name = panel.new_webhook.name.text.trim().to_owned();
                let Some(channel) = panel.new_webhook.channel.filter(|_| !name.is_empty()) else {
                    // What's missing takes the keyboard: the name, then the channel.
                    let missing = if name.is_empty() {
                        RowId::NewWebhookName
                    } else {
                        RowId::NewWebhookChannel
                    };
                    tx.focus(missing.key(), true);
                    return true;
                };
                self.server_send(
                    row,
                    ServerTarget::Webhook(WebhookTarget::Create { channel, name }),
                );
            }
            RowId::WebhooksState => self.read_webhooks(),
            RowId::RevokeWebhook(webhook) => {
                self.server_send(row, ServerTarget::Webhook(WebhookTarget::Revoke(webhook)));
            }
            _ => return false,
        }
        true
    }

    /// Reveal or Hide on a new webhook's token.
    pub(crate) fn toggle_webhook_token(&mut self) {
        if let Some(made) = self
            .settings
            .as_mut()
            .and_then(|panel| panel.made_webhook.as_mut())
        {
            made.revealed = !made.revealed;
        }
    }

    /// Copy on a new webhook's address or token: it goes to the clipboard, only now.
    pub(crate) fn settings_copy(&mut self, row: RowId, tx: &mut Tx) {
        let Some(facts) = self.server_facts() else {
            return;
        };
        let copied = match (row, &facts.made_webhook) {
            (RowId::WebhookUrl(webhook), _) if !facts.server_url.is_empty() => {
                post_url(&facts.server_url, webhook)
            }
            (RowId::WebhookToken(webhook), Some(made)) if made.webhook.id == webhook => {
                made.token.0.clone()
            }
            _ => return,
        };
        tx.copy(copied);
    }

    /// A webhook call answered well: the list follows, and a new webhook's page opens with its
    /// token.
    pub(super) fn webhook_answered(
        &mut self,
        target: &ServerTarget,
        created: Option<(WebhookFacts, WebhookToken)>,
    ) {
        let ServerTarget::Webhook(target) = target else {
            return;
        };
        if let Some((webhook, token)) = created {
            let id = webhook.id;
            // A list already read has it now; one not read yet draws its page from `made`.
            if let Some(watch) = self.server_admin.as_mut()
                && let WebhookList::Ready(list) = &watch.webhooks.list
            {
                let mut grown: Vec<WebhookFacts> = list.iter().cloned().collect();
                grown.push(webhook.clone());
                watch.webhooks.list = WebhookList::Ready(grown.into());
            }
            if let Some(panel) = self.settings.as_mut() {
                panel.new_webhook = crate::settings::scope::NewWebhookForm::default();
                panel.go(PageId::ServerWebhook(id));
                panel.made_webhook = Some(MadeWebhook {
                    webhook,
                    token,
                    revealed: false,
                });
            }
        }
        match target {
            WebhookTarget::Revoke(revoked) => {
                // Gone from the list now: the read that follows only confirms it.
                if let Some(watch) = self.server_admin.as_mut()
                    && let WebhookList::Ready(list) = &watch.webhooks.list
                {
                    let kept: Vec<WebhookFacts> = list
                        .iter()
                        .filter(|webhook| webhook.id != *revoked)
                        .cloned()
                        .collect();
                    watch.webhooks.list = WebhookList::Ready(kept.into());
                }
                if let Some(panel) = self.settings.as_mut() {
                    panel.go(PageId::ServerWebhooks);
                }
            }
            WebhookTarget::Image { webhook, .. } | WebhookTarget::RemoveImage(webhook) => {
                self.read_webhook_picture(*webhook);
            }
            WebhookTarget::Create { .. } | WebhookTarget::DisplayName { .. } => {}
        }
        self.read_webhooks();
    }
}

/// The SDK's call for `target`; a webhook made, with its token, for a creation.
pub(super) async fn send_webhook(
    session: &papo_sdk::Session,
    target: WebhookTarget,
) -> Result<Option<(WebhookFacts, WebhookToken)>, super::settings_account::AccountCallError> {
    let operations = session.operations();
    match target {
        WebhookTarget::Create { channel, name } => {
            let request = CreateWebhookRequest {
                channel_id: channel.to_string(),
                name,
            };
            let created = operations.create_webhook(request).await?;
            let made = created.value;
            let token = WebhookToken(made.token);
            return Ok(facts_of(made.webhook).map(|webhook| (webhook, token)));
        }
        WebhookTarget::DisplayName { webhook, name } => {
            let request = UpdateWebhookIdentityRequest {
                display_name: Some(name),
                avatar: None,
                avatar_format: None,
            };
            operations.update_webhook(webhook, request).await?;
        }
        WebhookTarget::Image { webhook, picture } => {
            let (turns, crop) = (picture.edit.quarter_turns, picture.edit.crop);
            operations
                .update_webhook_image_from_image(webhook, &picture.staged, turns, crop)
                .await?;
        }
        WebhookTarget::RemoveImage(webhook) => {
            let request = UpdateWebhookIdentityRequest {
                display_name: None,
                avatar: Some(String::new()),
                avatar_format: Some(String::new()),
            };
            operations.update_webhook(webhook, request).await?;
        }
        WebhookTarget::Revoke(webhook) => {
            operations.delete_webhook(webhook).await?;
        }
    }
    Ok(None)
}

/// The account's server's address as saved, for a webhook's address.
pub(super) fn server_url(shell: &Shell, account: AccountId) -> String {
    shell
        .nav
        .servers()
        .get(account.server())
        .map(|entry| entry.url.clone())
        .unwrap_or_default()
}
