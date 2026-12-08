//! Deterministic message mutation fixture and payload-free request counts; production validation remains backend-owned.

use crate::{
    ReceivedUpload, TestServer,
    response::{Reply, problem},
    server::State,
};
use papo_api::{
    Uuid,
    gateway::{
        KnownEvent, MessageDeleteEvent, MessageEditEvent, MessageEmbedsUpdateEvent, MessageEvent,
    },
    wire::{Attachment, Embed, Message, UpdateMessageRequest},
};
use serde_json::json;

/// Counts only dispatch/acceptance, never credentials or content.
#[derive(Clone, Copy, Default, Debug)]
pub struct OutgoingRequestCounts {
    /// Mutation requests whose headers reached the fixture, including rejected ones.
    pub requests: u64,
    /// Successfully accepted message creations; identical requests increment separately.
    pub accepted: u64,
}
impl TestServer {
    /// Suppresses this account's create, edit and delete gateway delivery, so HTTP receipt
    /// projection can be proved independently.
    pub async fn set_silent_outgoing(&self, silent: bool) {
        self.state.lock().await.silent_outgoing = silent;
    }
    /// Answers edits with a receipt that omits `content` and `edited_at`, as a backend outside
    /// the pinned contract might, so clients can prove they never settle history from it.
    pub async fn set_sparse_edit_receipts(&self, sparse: bool) {
        self.state.lock().await.sparse_edit_receipts = sparse;
    }
    /// Observes bounded payload-free dispatch counters.
    pub async fn outgoing_request_counts(&self) -> OutgoingRequestCounts {
        self.state.lock().await.outgoing
    }
}
pub(crate) fn relevant(method: &str, path: &str) -> bool {
    (path == "/messages" && method == "POST")
        || (path.starts_with("/messages/") && matches!(method, "PUT" | "DELETE"))
        || (path.ends_with("/reactions") && matches!(method, "POST" | "DELETE"))
}
pub(crate) fn handle_create(
    state: &mut State,
    user: Option<&str>,
    parts: &ReceivedUpload,
    path: &str,
) -> Reply {
    let Some(user) = user else {
        return problem(401, "unauthorized", path);
    };
    create(state, user, parts, path)
}

pub(crate) fn handle(
    state: &mut State,
    method: &str,
    path: &str,
    user: Option<&str>,
    body: &[u8],
) -> Option<Reply> {
    if !relevant(method, path) || path == "/messages" {
        return None;
    }
    let Some(user) = user else {
        return Some(problem(401, "unauthorized", path));
    };
    Some(mutate(state, user, method, path, body))
}
/// The files sent as spoilers, as the backend reads them: `spoiler_attachments`, a JSON array
/// of 0-based file indices (empty, blank or `null`: none), refused (400) when it is not one,
/// names a file out of range, or names a file an embed shows as its thumbnail or image; a file
/// named `SPOILER_…` is a spoiler too.
fn spoiler_indices(
    parts: &ReceivedUpload,
    embeds: &[papo_api::wire::EmbedInput],
) -> Result<std::collections::BTreeSet<usize>, u16> {
    let Some(value) = parts
        .fields
        .get("spoiler_attachments")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty() && *value != "null")
    else {
        return Ok(std::collections::BTreeSet::new());
    };
    let indices: Vec<i64> = serde_json::from_str(value).map_err(|_| 400_u16)?;
    let shown_by_embed = |name: &str| {
        embeds.iter().any(|embed| {
            [&embed.thumbnail, &embed.image]
                .into_iter()
                .flatten()
                .any(|media| media.attachment_name.as_deref() == Some(name))
        })
    };
    indices
        .into_iter()
        .map(|index| {
            let index = usize::try_from(index).map_err(|_| 400_u16)?;
            let file = parts.files.get(index).ok_or(400_u16)?;
            if shown_by_embed(&file.filename) {
                return Err(400);
            }
            Ok(index)
        })
        .collect()
}

fn validate_create(state: &State, user: &str, parts: &ReceivedUpload) -> Result<(), u16> {
    let channel = parts.fields.get("channel_id").ok_or(400_u16)?;
    if !state.resources.channels.contains_key(channel) {
        return Err(404);
    }
    if !state.history.readable(user, channel) {
        return Err(403);
    }
    let embeds = parts
        .fields
        .get("embeds")
        .map(|value| serde_json::from_str::<Vec<papo_api::wire::EmbedInput>>(value))
        .transpose()
        .map_err(|_| 400_u16)?
        .unwrap_or_default();
    if parts.fields.get("content").is_none_or(String::is_empty)
        && parts.files.is_empty()
        && embeds.is_empty()
    {
        return Err(400);
    }
    spoiler_indices(parts, &embeds)?;
    if let Some(reply) = parts.fields.get("reply_to") {
        let id = reply.parse::<Uuid>().map_err(|_| 400_u16)?;
        if state
            .history
            .message(id)
            .and_then(|message| message.channel_id.as_ref())
            != Some(channel)
        {
            return Err(404);
        }
    }
    Ok(())
}
fn create(state: &mut State, user: &str, parts: &ReceivedUpload, path: &str) -> Reply {
    let Some(channel) = parts.fields.get("channel_id") else {
        return problem(400, "invalid-param", path);
    };
    if let Err(status) = validate_create(state, user, parts) {
        return problem(status, "invalid-param", path);
    }
    let Some(counter) = state.outgoing.accepted.checked_add(1) else {
        return problem(500, "internal", path);
    };
    let Some(created_at) = i64::try_from(counter)
        .ok()
        .and_then(|offset_us| 1_769_904_000_000_000_i64.checked_add(offset_us))
        .and_then(chrono::DateTime::from_timestamp_micros)
    else {
        return problem(500, "internal", path);
    };
    let id = Uuid::from_u128(0x9000_0000_0000_4000_8000_0000_0000_0000 + u128::from(counter))
        .to_string();
    let embed_inputs: Vec<papo_api::wire::EmbedInput> = parts
        .fields
        .get("embeds")
        .and_then(|value| serde_json::from_str(value).ok())
        .unwrap_or_default();
    // `validate_create` already refused a list it could not read.
    let spoilers = spoiler_indices(parts, &embed_inputs).unwrap_or_default();
    let attachments = parts
        .files
        .iter()
        .enumerate()
        .map(|(index, file)| Attachment {
            id: Some(
                Uuid::from_u128(
                    0xa000_0000_0000_4000_8000_0000_0000_0000
                        + u128::from(counter) * 10
                        + index as u128,
                )
                .to_string(),
            ),
            original_file_name: Some(file.filename.clone()),
            size_bytes: i64::try_from(file.size_bytes).ok(),
            spoiler: Some(spoilers.contains(&index) || file.filename.starts_with("SPOILER_")),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let message = Message {
        id: Some(id.clone()),
        channel_id: Some(channel.clone()),
        author_id: Some(user.to_owned()),
        content: parts.fields.get("content").cloned(),
        reply_to: parts.fields.get("reply_to").cloned(),
        created_at: Some(created_at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)),
        embeds: Some(response_embeds(parts, &attachments)),
        attachments: Some(attachments.clone()),
        ..Default::default()
    };
    if state.history.insert(message.clone()).is_err() {
        return problem(500, "internal", path);
    }
    state.outgoing.accepted = counter;
    let event = KnownEvent::Message(Box::new(MessageEvent {
        id,
        channel_id: channel.clone(),
        author_id: user.to_owned(),
        content: message.content.clone().unwrap_or_default(),
        created_at: message.created_at.clone().unwrap_or_default(),
        reply_to: message.reply_to.clone(),
        attachments,
        ..Default::default()
    }));
    if !state.silent_outgoing {
        let _ = crate::history_controls::emit_channel(state, channel, event);
    }
    Reply::json(201, json!(message))
}
fn mutate(state: &mut State, user: &str, method: &str, path: &str, body: &[u8]) -> Reply {
    let fields: Vec<_> = path.split('/').filter(|s| !s.is_empty()).collect();
    if fields.first() == Some(&"messages") {
        let Some(id) = fields.get(1).and_then(|id| id.parse::<Uuid>().ok()) else {
            return problem(400, "invalid-param", path);
        };
        let Some(message) = state.history.message(id) else {
            return problem(404, "not-found", path);
        };
        if message.author_id.as_deref() != Some(user) {
            return problem(403, "forbidden", path);
        }
        let channel = message.channel_id.clone().unwrap_or_default();
        if method == "DELETE" {
            state.history.remove(id);
            if !state.silent_outgoing {
                let _ = crate::history_controls::emit_channel(
                    state,
                    &channel,
                    KnownEvent::MessageDelete(Box::new(MessageDeleteEvent {
                        id: id.to_string(),
                        channel_id: channel.clone(),
                    })),
                );
            }
            return Reply::empty();
        }
        let Ok(request) = serde_json::from_slice::<UpdateMessageRequest>(body) else {
            return problem(400, "invalid-param", path);
        };
        let Some(message) = state.history.message_mut(id) else {
            return problem(404, "not-found", path);
        };
        message.content = Some(request.content.clone());
        state.edits = state.edits.saturating_add(1);
        let edited_at = format!("2026-02-02T00:00:00.{:06}Z", state.edits.min(999_999));
        let Some(message) = state.history.message_mut(id) else {
            return problem(404, "not-found", path);
        };
        message.edited_at = Some(edited_at.clone());
        // Custom embeds as the backend stores them: their text fields.
        let embeds = request.embeds.map(|inputs| {
            inputs
                .into_iter()
                .map(|input| Embed {
                    title: input.title,
                    description: input.description,
                    url: input.url,
                    ..Embed::default()
                })
                .collect::<Vec<_>>()
        });
        if let Some(embeds) = &embeds {
            message.embeds = Some(embeds.clone());
        }
        let mut receipt = message.clone();
        if state.sparse_edit_receipts {
            receipt.content = None;
            receipt.edited_at = None;
        }
        let reply = Reply::json(200, json!(receipt));
        if !state.silent_outgoing {
            if let Some(embeds) = embeds {
                let _ = crate::history_controls::emit_channel(
                    state,
                    &channel,
                    KnownEvent::MessageEmbedsUpdate(Box::new(MessageEmbedsUpdateEvent {
                        channel_id: channel.clone(),
                        message_id: id.to_string(),
                        embeds,
                    })),
                );
            }
            let _ = crate::history_controls::emit_channel(
                state,
                &channel,
                KnownEvent::MessageEdit(Box::new(MessageEditEvent {
                    id: id.to_string(),
                    channel_id: channel.clone(),
                    content: request.content,
                    edited_at,
                })),
            );
        }
        return reply;
    }
    // SDK tests assert the resolved message ID via the same authoritative history map.
    let Some(id) = fields.get(3).and_then(|id| id.parse::<Uuid>().ok()) else {
        return problem(400, "invalid-param", path);
    };
    if !state.history.contains(id) {
        return problem(404, "not-found", path);
    }
    if method == "DELETE" {
        Reply::empty()
    } else {
        Reply::json(201, json!({}))
    }
}

fn response_embeds(
    parts: &ReceivedUpload,
    attachments: &[Attachment],
) -> Vec<papo_api::wire::Embed> {
    let mut embeds: Vec<serde_json::Value> = parts
        .fields
        .get("embeds")
        .and_then(|v| serde_json::from_str(v).ok())
        .unwrap_or_default();
    for embed in &mut embeds {
        for field in ["image", "thumbnail", "video"] {
            if let Some(media) = embed
                .get_mut(field)
                .and_then(serde_json::Value::as_object_mut)
                && let Some(name) = media
                    .remove("attachment_name")
                    .and_then(|v| v.as_str().map(str::to_owned))
                && let Some(attachment) = attachments
                    .iter()
                    .find(|file| file.original_file_name.as_deref() == Some(&name))
            {
                media.insert(
                    "url".into(),
                    json!(format!(
                        "/media/{}",
                        attachment.id.as_deref().unwrap_or_default()
                    )),
                );
                media.insert("size_bytes".into(), json!(attachment.size_bytes));
            }
        }
    }
    embeds
        .into_iter()
        .filter_map(|embed| serde_json::from_value(embed).ok())
        .collect()
}
