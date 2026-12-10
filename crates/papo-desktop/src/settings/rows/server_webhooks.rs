//! Server settings › Webhooks (`docs/design.md` §8): Create webhook, then every webhook ›; a
//! webhook's page holds its display name, name, channel, image and Revoke webhook.
//!
//! A webhook's token is the only credential that posts as it, and the backend shows it once,
//! when the webhook is made: its page then shows where to post and the token, each with Copy,
//! until the page is left. Nothing keeps it after that. A webhook's channel and name are fixed
//! once it is made (the backend takes only its display name and image afterwards).
//!
//! Owns the rows; reading, changing and copying are the shell's
//! (`shell/server_settings_webhooks.rs`).

use papo_sdk::Uuid;

use super::server::{ServerFacts, WebhookFacts, WebhookList};
use super::{Group, Kind, Row};
use crate::image_editor::state::Use;
use crate::settings::{PageId, RowId};
use crate::strings;

/// A value a row shows with Copy: a new webhook's address, or its token, which shows as dots
/// until Reveal.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CopyValue {
    /// What the row shows: the value, or dots while it is hidden (the token is then not in the
    /// row at all).
    pub(crate) shown: String,
    /// For a secret, whether it is revealed now; none for a value that is never hidden.
    pub(crate) revealed: Option<bool>,
}

/// A hidden token's stand-in, the same length whatever the token's.
const HIDDEN: &str = "••••••••••••••••";

/// The longest name the backend takes for a webhook.
pub(crate) use papo_sdk_ui::WEBHOOK_NAME_MAX_CHARS as WEBHOOK_NAME_MOST;

/// The longest display name the backend takes for a webhook.
pub(crate) use papo_sdk_ui::WEBHOOK_DISPLAY_NAME_MAX_CHARS as DISPLAY_NAME_MOST;

pub(super) fn of(page: PageId, facts: &ServerFacts) -> Vec<Group> {
    match page {
        PageId::ServerWebhooks => list(facts),
        PageId::ServerNewWebhook => new_webhook(facts),
        PageId::ServerWebhook(id) => facts
            .webhook(id)
            .map(|webhook| webhook_page(webhook, facts))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Where a webhook posts its messages, on the server at `server_url`.
pub(crate) fn post_url(server_url: &str, webhook: Uuid) -> String {
    papo_sdk_ui::webhook_post_url(server_url, webhook)
}

fn list(facts: &ServerFacts) -> Vec<Group> {
    let create = Group {
        title: None,
        rows: vec![Row {
            id: RowId::CreateWebhook,
            title: strings::server_create_webhook().to_owned(),
            sub: Some(strings::server_create_webhook_sub().to_owned()),
            kind: Kind::SubPage(PageId::ServerNewWebhook, String::new()),
        }],
    };
    let rows = match &facts.webhooks {
        WebhookList::Loading => vec![Row {
            id: RowId::WebhooksState,
            title: strings::server_webhooks_loading().to_owned(),
            sub: None,
            kind: Kind::Note,
        }],
        WebhookList::Failed => vec![Row {
            id: RowId::WebhooksState,
            title: strings::server_webhooks_failed().to_owned(),
            sub: None,
            kind: Kind::Action,
        }],
        WebhookList::Ready(webhooks) if webhooks.is_empty() => vec![Row {
            id: RowId::WebhooksState,
            title: strings::server_no_webhooks().to_owned(),
            sub: None,
            kind: Kind::Note,
        }],
        WebhookList::Ready(webhooks) => webhooks
            .iter()
            .map(|webhook| Row {
                id: RowId::ServerWebhookItem(webhook.id),
                title: webhook.shown_name().to_owned(),
                sub: Some(facts.channel_label(webhook.channel)),
                kind: Kind::SubPage(PageId::ServerWebhook(webhook.id), String::new()),
            })
            .collect(),
    };
    vec![create, Group { title: None, rows }]
}

fn new_webhook(facts: &ServerFacts) -> Vec<Group> {
    let (name, channel) = &facts.new_webhook;
    vec![Group {
        title: None,
        rows: vec![
            Row {
                id: RowId::NewWebhookName,
                title: strings::server_webhook_name().to_owned(),
                sub: Some(strings::server_webhook_name_sub().to_owned()),
                kind: Kind::Text {
                    value: (!name.is_empty()).then(|| name.clone()),
                    placeholder: strings::server_webhook_name_placeholder().to_owned(),
                    most: WEBHOOK_NAME_MOST,
                    editable: true,
                },
            },
            Row {
                id: RowId::NewWebhookChannel,
                title: strings::server_webhook_channel().to_owned(),
                sub: Some(strings::server_webhook_channel_sub().to_owned()),
                kind: Kind::Choice(match channel {
                    Some(_) => facts.channel_label(*channel),
                    None => strings::server_choose_channel().to_owned(),
                }),
            },
            Row {
                id: RowId::NewWebhookCreate,
                title: strings::server_create_webhook().to_owned(),
                sub: None,
                kind: Kind::Action,
            },
        ],
    }]
}

fn webhook_page(webhook: &WebhookFacts, facts: &ServerFacts) -> Vec<Group> {
    let id = webhook.id;
    let mut groups = Vec::new();
    if let Some(made) = facts
        .made_webhook
        .as_ref()
        .filter(|made| made.webhook.id == id)
    {
        let mut rows = Vec::new();
        // Without the server's address (not in the server list), no address is shown rather
        // than a wrong one.
        if !facts.server_url.is_empty() {
            rows.push(Row {
                id: RowId::WebhookUrl(id),
                title: strings::server_webhook_url().to_owned(),
                sub: None,
                kind: Kind::Copyable(CopyValue {
                    shown: post_url(&facts.server_url, id),
                    revealed: None,
                }),
            });
        }
        rows.push(Row {
            id: RowId::WebhookToken(id),
            title: strings::server_webhook_token().to_owned(),
            sub: Some(strings::server_webhook_token_sub().to_owned()),
            kind: Kind::Copyable(CopyValue {
                shown: if made.revealed {
                    made.token.0.clone()
                } else {
                    HIDDEN.to_owned()
                },
                revealed: Some(made.revealed),
            }),
        });
        groups.push(Group {
            title: Some(strings::server_webhook_once().to_owned()),
            rows,
        });
    }
    groups.push(Group {
        title: None,
        rows: vec![
            Row {
                id: RowId::WebhookDisplayName(id),
                title: strings::server_webhook_display_name().to_owned(),
                sub: Some(strings::server_webhook_display_name_sub().to_owned()),
                kind: Kind::Text {
                    value: webhook.display_name.clone(),
                    placeholder: webhook.name.clone(),
                    most: DISPLAY_NAME_MOST,
                    editable: true,
                },
            },
            Row {
                id: RowId::WebhookName(id),
                title: strings::server_webhook_name().to_owned(),
                sub: None,
                kind: Kind::Value(webhook.name.clone()),
            },
            Row {
                id: RowId::WebhookChannel(id),
                title: strings::server_webhook_channel().to_owned(),
                sub: Some(strings::server_webhook_channel_fixed().to_owned()),
                kind: Kind::Value(facts.channel_label(webhook.channel)),
            },
            Row {
                id: RowId::WebhookImage,
                title: strings::editor_webhook_image().to_owned(),
                sub: None,
                kind: Kind::Picture(Use::WebhookImage),
            },
        ],
    });
    groups.push(Group {
        title: None,
        rows: vec![Row {
            id: RowId::RevokeWebhook(id),
            title: strings::server_revoke_webhook().to_owned(),
            sub: Some(strings::server_revoke_webhook_sub().to_owned()),
            kind: Kind::Destructive {
                question: strings::server_revoke_webhook_question(webhook.shown_name()),
                confirm: strings::server_revoke().to_owned(),
                asking: facts.asking == Some(RowId::RevokeWebhook(id)),
                busy: facts.waiting == Some(RowId::RevokeWebhook(id)),
            },
        }],
    });
    groups
}

#[cfg(test)]
mod tests {
    use papo_sdk::Uuid;

    use super::post_url;

    #[test]
    fn a_webhook_posts_to_its_messages_on_the_server() {
        let id = Uuid::from_u128(7);
        assert_eq!(
            post_url("https://papo.example/", id),
            format!("https://papo.example/webhooks/{id}/messages")
        );
    }
}
