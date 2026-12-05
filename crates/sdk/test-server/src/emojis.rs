//! Owns the fixture server's custom emoji roster, its pages and the `emoji_created` it
//! broadcasts after a creation, as the backend does (without the image); leaves authorization
//! and the SDK's catalog semantics outside.

use std::collections::BTreeMap;

use papo_api::wire::{CreateEmojiRequest, Emoji, EmojiListResponse};
use serde_json::json;

use base64::Engine;

use crate::{
    TestServer,
    presence::Presence,
    resources::Resources,
    response::{Reply, problem},
};

/// The backend's page size for `GET /emojis`.
const PAGE_LEN: usize = 25;

/// One of the fixture server's custom emoji.
#[derive(Clone, Debug)]
pub struct ServerEmoji {
    /// Backend UUID.
    pub id: String,
    /// Shortcode name without colons.
    pub name: String,
    /// Encoded image format (`png`, `gif`, …).
    pub format: String,
    /// Creation time, also the list's order.
    pub created_at: String,
    /// The encoded image; sent base64 as the backend does.
    pub image: Vec<u8>,
}

impl TestServer {
    /// Replaces the server's custom emoji, announcing nothing: clients see the change when they
    /// list again, or on an `emoji_created` a test emits (`emit_event`). The backend sends no
    /// event for a deletion.
    pub async fn set_emojis(&self, emojis: Vec<ServerEmoji>) {
        self.state.lock().await.resources.emojis = emojis
            .into_iter()
            .map(|emoji| Emoji {
                id: Some(emoji.id),
                name: Some(emoji.name),
                format: Some(emoji.format),
                image_blob: Some(base64::engine::general_purpose::STANDARD.encode(emoji.image)),
                created_by: None,
                created_at: Some(emoji.created_at),
            })
            .collect();
    }

    /// How many `GET /emojis` pages the server has answered.
    pub async fn emoji_pages_served(&self) -> u64 {
        self.state.lock().await.resources.emoji_pages_served
    }
}

impl Resources {
    /// `POST /emojis`: adds the emoji after every other one in the list's order, with an id and
    /// a time that follow from how many were added (no clock, no randomness).
    pub(crate) fn create_emoji(&mut self, body: &[u8], user_id: &str) -> Reply {
        let Ok(request) = serde_json::from_slice::<CreateEmojiRequest>(body) else {
            return problem(400, "invalid-param", "/emojis");
        };
        if self
            .emojis
            .iter()
            .any(|emoji| emoji.name.as_deref() == Some(request.name.as_str()))
        {
            return problem(409, "conflict", "/emojis");
        }
        self.emojis_created = self.emojis_created.saturating_add(1);
        let emoji = Emoji {
            id: Some(
                papo_api::Uuid::from_u128(0xE_C000 + u128::from(self.emojis_created)).to_string(),
            ),
            name: Some(request.name),
            format: Some(request.format),
            image_blob: Some(request.image_blob),
            created_by: Some(user_id.to_owned()),
            created_at: Some(format!("2099-01-01T00:00:{:02}Z", self.emojis_created % 60)),
        };
        self.emojis.push(emoji.clone());
        Reply::json(201, json!(emoji))
    }

    /// `DELETE /emojis/{id}`: removes it, or 404.
    pub(crate) fn delete_emoji(&mut self, path: &str) -> Reply {
        let id = path.strip_prefix("/emojis/").unwrap_or_default();
        let before = self.emojis.len();
        self.emojis.retain(|emoji| emoji.id.as_deref() != Some(id));
        if self.emojis.len() == before {
            return problem(404, "not-found", path);
        }
        Reply::empty()
    }

    /// One page of the roster in `(created_at, id)` order after the `since` / `last_id` cursor,
    /// as the backend pages it.
    pub(crate) fn emoji_page(&mut self, query: &str) -> Reply {
        self.emoji_pages_served = self.emoji_pages_served.saturating_add(1);
        let parameters: BTreeMap<_, _> = url::form_urlencoded::parse(query.as_bytes()).collect();
        if parameters
            .get("order")
            .is_some_and(|order| order.as_ref() != "asc")
        {
            return problem(400, "invalid-param", "/emojis");
        }
        let since = parameters.get("since").map(AsRef::as_ref);
        let last_id = parameters.get("last_id").map_or("", AsRef::as_ref);
        let key = |emoji: &Emoji| {
            (
                emoji.created_at.clone().unwrap_or_default(),
                emoji.id.clone().unwrap_or_default(),
            )
        };
        let mut after: Vec<&Emoji> = self
            .emojis
            .iter()
            .filter(|emoji| {
                since.is_none_or(|since| {
                    let (created_at, id) = key(emoji);
                    (created_at.as_str(), id.as_str()) > (since, last_id)
                })
            })
            .collect();
        after.sort_by_key(|emoji| key(emoji));
        let has_more = after.len() > PAGE_LEN;
        let emojis = after.into_iter().take(PAGE_LEN).cloned().collect();
        Reply::json(
            200,
            json!(EmojiListResponse {
                emojis: Some(emojis),
                has_more: Some(has_more),
            }),
        )
    }
}

/// Broadcasts `emoji_created` to every connected client after `POST /emojis` answered `reply`
/// with a new emoji, as the backend does: the emoji's fields without its image.
pub(crate) fn announce_created(presence: &Presence, method: &str, path: &str, reply: &Reply) {
    if method != "POST" || path != "/emojis" || reply.status != 201 {
        return;
    }
    let Some(emoji) = reply.body.as_ref() else {
        return;
    };
    presence.emit(
        None,
        json!({
            "type": "emoji_created",
            "emoji": {
                "id": emoji["id"],
                "name": emoji["name"],
                "format": emoji["format"],
                "created_by": emoji["created_by"],
                "created_at": emoji["created_at"],
            },
        }),
    );
}
