//! Owns the fixture server's answer to a webhook's identity change; leaves the webhook roster,
//! its token and its image bytes (`encoded_media`) to the tests that script them.

use papo_api::wire::{UpdateWebhookIdentityRequest, Webhook};
use serde_json::json;

use crate::{
    resources::Resources,
    response::{Reply, problem},
};

impl Resources {
    /// `PATCH /webhooks/{id}`: answers with the webhook as changed. Nothing is stored: a test
    /// scripts the image the webhook's avatar route serves next.
    pub(crate) fn update_webhook(path: &str, body: &[u8]) -> Reply {
        let Some(id) = path
            .strip_prefix("/webhooks/")
            .filter(|id| !id.contains('/'))
        else {
            return problem(404, "not-found", path);
        };
        let Ok(request) = serde_json::from_slice::<UpdateWebhookIdentityRequest>(body) else {
            return problem(400, "invalid-param", path);
        };
        let webhook = Webhook {
            id: Some(id.to_owned()),
            name: Some("fixture".to_owned()),
            display_name: request.display_name,
            ..Webhook::default()
        };
        Reply::json(200, json!(webhook))
    }
}
