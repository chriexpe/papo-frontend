//! A sample channel's script turned into the items an SDK timeline window holds: each line a
//! wire message (author, local time, Markdown, reply, reactions, attachments, link previews)
//! parsed by the SDK's own Markdown parser, with date separators where the day changes and the
//! originals of replies resolved, so the conversation's renderer draws it as it draws a server's.
//!
//! Owns the shape of a script; what each channel says is its own module's.

use std::sync::Arc;

use imbl::Vector;
use papo_sdk::{Message, Uuid};
use papo_sdk_ui::message_content::MessageContent;
use papo_sdk_ui::{ReplyOriginal, TimelineItem};
use serde_json::{Value, json};

use super::assets::Asset;
use super::cast::{BIA, CECILIA, DANI, IRIS, NANDO, PAPO_NOTES, RAVI};
use super::wire::wire_row;
use crate::strings::{self, ShowroomLine};
use crate::timeline::local_time::LocalTime;

const MICROS_PER_MINUTE: i64 = 60_000_000;
const MINUTES_PER_DAY: i64 = 24 * 60;

/// Who says a line.
#[derive(Clone, Copy)]
pub(super) enum Author {
    /// One of the server's people.
    Person(Uuid),
    /// The server's app, which posts with the APP badge.
    App,
}

/// What a line answers.
#[derive(Clone, Copy)]
pub(super) enum Reply {
    None,
    /// An earlier line of the same channel.
    To(Uuid),
    /// A message that was deleted since: the reply line says so.
    Deleted,
}

/// A reaction on a line: its emoji, how many reacted, and whether Dani is among them.
pub(super) struct Reaction {
    pub(super) emoji: &'static str,
    pub(super) count: i64,
    pub(super) mine: bool,
}

/// A link preview the server attached to a line (`docs/design.md` §15.1): the generic card's
/// parts, its picture bundled. A card with a picture takes the picture's identity as its own,
/// which is the key the media store asks for its bytes by.
pub(super) struct Card {
    /// The identity of a card without a picture.
    pub(super) id: Uuid,
    pub(super) url: &'static str,
    pub(super) site: &'static str,
    pub(super) title: &'static str,
    pub(super) description: &'static str,
    pub(super) picture: Option<&'static Asset>,
}

/// One line of a channel's script.
pub(super) struct Line {
    pub(super) id: Uuid,
    pub(super) author: Author,
    /// How many days before today it was said (0 is today).
    pub(super) days_ago: i64,
    /// Minutes after that day's local midnight.
    pub(super) minute: i64,
    pub(super) text: ShowroomLine,
    pub(super) reply: Reply,
    pub(super) reactions: &'static [Reaction],
    pub(super) attachments: &'static [&'static Asset],
    pub(super) cards: &'static [Card],
    /// Edited once, a minute after it was said.
    pub(super) edited: bool,
}

impl Line {
    /// A plain line by `author`, said `minute` minutes after midnight `days_ago` days ago.
    pub(super) const fn new(
        id: Uuid,
        author: Author,
        days_ago: i64,
        minute: i64,
        text: ShowroomLine,
    ) -> Line {
        Line {
            id,
            author,
            days_ago,
            minute,
            text,
            reply: Reply::None,
            reactions: &[],
            attachments: &[],
            cards: &[],
            edited: false,
        }
    }
}

/// Hours and minutes as minutes after midnight.
pub(super) const fn at(hours: i64, minutes: i64) -> i64 {
    hours * 60 + minutes
}

/// The script `lines` of channel `channel` as timeline items, oldest first, at today's local date
/// in `time`.
pub(super) fn items(lines: &[Line], channel: Uuid, time: &LocalTime) -> Vector<Arc<TimelineItem>> {
    let today_start_us = time.today_start_us();
    let mentions = mention_tokens();
    let arguments: Vec<(&str, &dyn std::fmt::Display)> = mentions
        .iter()
        .map(|(name, token)| (*name, token as &dyn std::fmt::Display))
        .collect();
    let mut held: Vec<(Uuid, Arc<Message>, Arc<MessageContent>)> = Vec::new();
    let mut items = Vector::new();
    let mut day = None;
    for line in lines {
        let at_us =
            today_start_us + (line.minute - line.days_ago * MINUTES_PER_DAY) * MICROS_PER_MINUTE;
        let text = strings::showroom_line(line.text, &arguments);
        let Some(message) = message(line, channel, &text, at_us) else {
            continue;
        };
        let message = Arc::new(message);
        let content = Arc::new(MessageContent::parse(&text));
        let this_day = time.day_of(at_us);
        if day != Some(this_day) {
            day = Some(this_day);
            items.push_back(Arc::new(TimelineItem::DateSeparator {
                day: this_day,
                before: line.id,
            }));
        }
        let reply = match line.reply {
            Reply::None => None,
            Reply::Deleted => Some(ReplyOriginal::Deleted),
            Reply::To(original) => {
                held.iter()
                    .find(|(id, _, _)| *id == original)
                    .map(|(id, message, content)| ReplyOriginal::Held {
                        id: *id,
                        message: Arc::clone(message),
                        content: Arc::clone(content),
                    })
            }
        };
        held.push((line.id, Arc::clone(&message), Arc::clone(&content)));
        items.push_back(Arc::new(TimelineItem::Message {
            id: line.id,
            message,
            content,
            reply,
            pending: None,
        }));
    }
    items
}

/// The mention token each `{{name}}` place in a line takes.
fn mention_tokens() -> [(&'static str, String); 6] {
    let token = |id: Uuid| format!("@mention(<@{id}>)");
    [
        ("cecilia", token(CECILIA)),
        ("bia", token(BIA)),
        ("nando", token(NANDO)),
        ("iris", token(IRIS)),
        ("ravi", token(RAVI)),
        ("dani", token(DANI)),
    ]
}

/// Line `line` of channel `channel` with its text `text`, said at `at_us`, as the wire sends a
/// message.
fn message(line: &Line, channel: Uuid, text: &str, at_us: i64) -> Option<Message> {
    let created_at = timestamp(at_us)?;
    let mut row = json!({
        "id": line.id.to_string(),
        "channel_id": channel.to_string(),
        "content": text,
        "created_at": created_at,
    });
    match line.author {
        Author::Person(id) => row["author_id"] = json!(id.to_string()),
        Author::App => {
            row["webhook_id"] = json!(PAPO_NOTES.to_string());
            row["external_author"] = json!({
                "source": "webhook",
                "id": PAPO_NOTES.to_string(),
                "name": strings::showroom_app_name(),
            });
        }
    }
    if line.edited {
        row["edited_at"] = json!(timestamp(at_us + MICROS_PER_MINUTE)?);
    }
    if !line.reactions.is_empty() {
        row["reactions"] = line
            .reactions
            .iter()
            .map(|reaction| json!({ "unicode": reaction.emoji, "count": reaction.count }))
            .collect();
        row["user_reactions"] = line
            .reactions
            .iter()
            .filter(|reaction| reaction.mine)
            .map(|reaction| json!({ "unicode": reaction.emoji }))
            .collect();
    }
    if !line.attachments.is_empty() {
        row["attachments"] = line
            .attachments
            .iter()
            .map(|asset| attachment(asset, &created_at))
            .collect();
    }
    if !line.cards.is_empty() {
        row["embeds"] = line
            .cards
            .iter()
            .map(|card| embed(card, &created_at))
            .collect();
    }
    wire_row!(row)
}

/// `asset` as the wire describes an attachment: no server thumbnail, so the original is what
/// the media store reads.
fn attachment(asset: &Asset, created_at: &str) -> Value {
    let mut row = json!({
        "id": asset.id.to_string(),
        "mime_type": asset.mime,
        "original_file_name": asset.name,
        "size_bytes": asset.size_bytes,
        "created_at": created_at,
    });
    if let Some((width, height)) = asset.size_px {
        row["width"] = json!(width);
        row["height"] = json!(height);
    }
    row
}

/// `card` as the wire describes a link preview: the generic card and its relayed picture.
fn embed(card: &Card, created_at: &str) -> Value {
    let id = card.picture.map_or(card.id, |picture| picture.id);
    let mut row = json!({
        "id": id.to_string(),
        "source_type": "link",
        "url": card.url,
        "site_name": card.site,
        "title": card.title,
        "description": card.description,
        "created_at": created_at,
        "fetched_at": created_at,
    });
    if let Some(picture) = card.picture {
        let (width, height) = picture.size_px.unwrap_or_default();
        // The server relays one picture per card, as its thumbnail (§15.2).
        row["thumbnail"] = json!({
            "mime_type": picture.mime,
            "width": width,
            "height": height,
            "size_bytes": picture.size_bytes,
        });
    }
    row
}

/// `at_us` (Unix microseconds) as the wire writes a time.
fn timestamp(at_us: i64) -> Option<String> {
    chrono::DateTime::from_timestamp_micros(at_us)
        .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}
