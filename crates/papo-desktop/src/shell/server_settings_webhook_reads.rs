//! Server settings › Webhooks' reads (`docs/design.md` §8): the server's webhooks (they
//! aren't in the account's resources) and the open webhook's image. Each read lands only while
//! it is the newest of its kind and its panel's account is still the one shown.
//!
//! Owns what was read; the transitions are `server_settings_webhooks`', the rows
//! `settings::rows::server_webhooks`'.

use papo_sdk::operations::webhooks::Webhook;
use papo_sdk::{AccountId, MediaSource, Uuid};

use super::Shell;
use crate::settings::PageId;
use crate::settings::rows::server::{WebhookFacts, WebhookList};

/// A webhook's image as server settings draw it, in points.
const WEBHOOK_IMAGE_PT: f32 = 64.0;

/// The webhooks' state in the panel's watch.
#[derive(Default)]
pub(crate) struct WebhookReads {
    /// The list as last read.
    pub(super) list: WebhookList,
    /// The read in flight, if one is: its answer lands only while it is the newest.
    ticket: u64,
    reading: bool,
    /// The open webhook's image, once read: whose, and the image (none when it has none).
    pub(super) picture: Option<(Uuid, Option<rune::Image>)>,
    /// The newest image read: an older one's answer is dropped.
    picture_ticket: u64,
}

impl Shell {
    /// A Webhooks page opened: the list is read when it hasn't been, and a webhook's page reads
    /// its image.
    pub(super) fn webhooks_page_opened(&mut self, page: PageId) {
        let unread = self.server_admin.as_ref().is_some_and(|watch| {
            matches!(watch.webhooks.list, WebhookList::Loading) && !watch.webhooks.reading
        });
        if unread {
            self.read_webhooks();
        }
        if let PageId::ServerWebhook(webhook) = page {
            self.read_webhook_picture(webhook);
        }
    }

    /// Reads the server's webhooks again.
    pub(super) fn read_webhooks(&mut self) {
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let Some(watch) = self.server_admin.as_mut() else {
            return;
        };
        watch.webhooks.ticket += 1;
        watch.webhooks.reading = true;
        let (account, ticket) = (watch.account, watch.webhooks.ticket);
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let read = match client.session(account) {
                Ok(session) => session.operations().webhooks().await.ok(),
                Err(_) => None,
            };
            let list = read.map(|read| active(read.value.webhooks.unwrap_or_default()));
            updates.send(move |shell| shell.webhooks_read(account, ticket, list));
        });
    }

    /// The read `ticket` of `account`'s webhooks answered.
    fn webhooks_read(
        &mut self,
        account: AccountId,
        ticket: u64,
        list: Option<Vec<WebhookFacts>>,
    ) -> bool {
        let Some(watch) = self
            .server_admin
            .as_mut()
            .filter(|watch| watch.account == account && watch.webhooks.ticket == ticket)
        else {
            return false;
        };
        watch.webhooks.reading = false;
        match list {
            Some(list) => watch.webhooks.list = WebhookList::Ready(list.into()),
            // A list already read stays when reading it again fails: its pages keep drawing.
            None if matches!(watch.webhooks.list, WebhookList::Ready(_)) => {}
            None => watch.webhooks.list = WebhookList::Failed,
        }
        // A webhook revoked elsewhere is gone from what was read: its page goes.
        self.fit_server_page();
        true
    }

    /// The newest read of the webhooks failing, as its answer would come: the tests.
    #[cfg(test)]
    pub(crate) fn webhooks_read_failed_for_test(&mut self) {
        let Some(watch) = self.server_admin.as_mut() else {
            return;
        };
        watch.webhooks.ticket += 1;
        let (account, ticket) = (watch.account, watch.webhooks.ticket);
        self.webhooks_read(account, ticket, None);
    }

    /// Reads webhook `webhook`'s image for its page.
    pub(super) fn read_webhook_picture(&mut self, webhook: Uuid) {
        let (Some(sdk), Some(images)) = (self.sdk.clone(), self.images.clone()) else {
            return;
        };
        let Some(watch) = self.server_admin.as_mut() else {
            return;
        };
        watch.webhooks.picture_ticket += 1;
        let (account, ticket) = (watch.account, watch.webhooks.picture_ticket);
        let scale = self.scale;
        let updates = sdk.updates();
        sdk.run(move |client| async move {
            let fetched = match client.session(account) {
                Ok(session) => session
                    .media()
                    .fetch(MediaSource::WebhookAvatar { webhook })
                    .await
                    .ok(),
                Err(_) => None,
            };
            let image = match fetched {
                Some(read) => Some(
                    super::staged_files::decoded(images.load_scaled(
                        read.value.bytes,
                        WEBHOOK_IMAGE_PT,
                        scale,
                    ))
                    .await,
                ),
                None => None,
            };
            updates.send(move |shell| {
                let Some(watch) = shell.server_admin.as_mut().filter(|watch| {
                    watch.account == account && watch.webhooks.picture_ticket == ticket
                }) else {
                    return false;
                };
                watch.webhooks.picture = Some((webhook, image));
                true
            });
        });
    }

    /// The open webhook's image, for its Image row.
    pub(super) fn webhook_picture(&self) -> Option<rune::Image> {
        let PageId::ServerWebhook(open) = self.settings.as_ref()?.page() else {
            return None;
        };
        let (webhook, image) = self.server_admin.as_ref()?.webhooks.picture.as_ref()?;
        (*webhook == open).then(|| image.clone()).flatten()
    }
}

/// The webhooks not revoked, by the name their messages show.
fn active(webhooks: Vec<Webhook>) -> Vec<WebhookFacts> {
    let mut list: Vec<WebhookFacts> = webhooks
        .into_iter()
        .filter(|webhook| webhook.revoked_at.is_none())
        .filter_map(facts_of)
        .collect();
    list.sort_by(|a, b| {
        crate::settings::search::fold(a.shown_name())
            .cmp(&crate::settings::search::fold(b.shown_name()))
    });
    list
}

/// What the page needs of a webhook from the backend; none without an id.
pub(super) fn facts_of(webhook: Webhook) -> Option<WebhookFacts> {
    Some(WebhookFacts {
        id: webhook.id?.parse().ok()?,
        name: webhook.name.unwrap_or_default(),
        display_name: webhook.display_name.filter(|name| !name.trim().is_empty()),
        channel: webhook.channel_id.and_then(|channel| channel.parse().ok()),
    })
}
