//! What server settings hold for a webhook before and after a call (`docs/design.md` §8):
//! New webhook's form, the change sent, and the webhook just made with its token.
//!
//! The token is the only credential that posts as its webhook, and the backend shows it once,
//! when the webhook is made. It is held in memory while the new webhook's page shows, never
//! written out by `Debug`, kept or logged. The calls are `shell/server_settings_webhooks.rs`'.

use papo_sdk::Uuid;

use super::rows::server::WebhookFacts;

/// A webhook's change.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum WebhookTarget {
    /// A new webhook posting into `channel`, named `name` (fixed once made).
    Create {
        channel: Uuid,
        name: String,
    },
    /// The name its messages show; empty goes back to its name.
    DisplayName {
        webhook: Uuid,
        name: String,
    },
    Image {
        webhook: Uuid,
        picture: super::ProfilePicture,
    },
    RemoveImage(Uuid),
    /// Its token stops working; the webhook goes.
    Revoke(Uuid),
}

/// A webhook's token, as the backend answered its creation.
#[derive(Clone, PartialEq)]
pub(crate) struct WebhookToken(pub(crate) String);

impl std::fmt::Debug for WebhookToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WebhookToken(…)")
    }
}

/// A webhook this panel just made, and its token: its page draws from it until the list has
/// it, and shows the token until the page is left.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MadeWebhook {
    pub(crate) webhook: WebhookFacts,
    pub(crate) token: WebhookToken,
    /// The token shows as dots until Reveal (Christian, 2026-12-03).
    pub(crate) revealed: bool,
}

/// New webhook's form before it is sent.
#[derive(Clone, Default)]
pub(crate) struct NewWebhookForm {
    pub(crate) name: rune::TextEdit,
    /// The channel it posts into.
    pub(crate) channel: Option<Uuid>,
}

#[cfg(test)]
mod tests {
    use papo_sdk::Uuid;

    use super::{MadeWebhook, WebhookToken};
    use crate::settings::rows::server::WebhookFacts;

    #[test]
    fn a_webhook_token_is_never_written_out_by_debug() {
        let token = WebhookToken("s3cr3t-token".to_owned());
        assert!(!format!("{token:?}").contains("s3cr3t"));
        let made = MadeWebhook {
            webhook: WebhookFacts {
                id: Uuid::nil(),
                name: "deploys".to_owned(),
                display_name: None,
                channel: None,
            },
            token,
            revealed: true,
        };
        assert!(!format!("{made:?}").contains("s3cr3t"));
    }
}
