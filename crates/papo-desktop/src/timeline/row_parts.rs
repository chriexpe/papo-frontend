//! What a message's row shows, read from the message, its neighbour, the
//! SDK's item (reply original, change in flight) and the view's state (the
//! composer's target, a jump's flash): its parts, whose hash is the row's
//! version. Drawing them is `message_row`'s.

use papo_sdk::{Message, Operation, Uuid};
use papo_sdk_ui::message_content::MessageContent;
use papo_sdk_ui::{
    ReactionChip, ReplyOriginal, attention, display_name, message_actions, reaction_chips,
};

use super::OpenTimeline;
use super::changes::ChangeState;
use super::content::mention_names;
use super::echoes::SendState;
use super::grouping::continues;
use super::hover_bar::{BAR_REACTIONS, Bar};
use super::message_row::{author_colour, author_name, created_us};
use super::reactions::Chip;
use super::reactors::ReactorList;
use super::reading::Boundary;
use super::replies::OriginalText;
use super::replies::original_text;
use super::reply_line::ReplyLine;
use super::view::Style;
use crate::avatar_photos::AvatarPhoto;
use crate::emoji_images::{EmojiLook, EmojiLooks};
use crate::strings;

/// A row's background (§4, Highlights: one per row, the strongest reason).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Highlight {
    None,
    /// It mentions you or everyone, or replies to you (every reply pings
    /// its author until the backend stores `notify_reply`).
    Mention,
    /// The composer points at it, or a jump just landed on it.
    Selected,
}

/// Who wrote a message, as its row names them.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) enum AuthorKind {
    /// A person of this server.
    Person,
    /// An app (a webhook) or an author bridged from elsewhere: the APP badge follows the name.
    App,
}

impl AuthorKind {
    /// The SDK's identity of `message`'s author.
    fn of(message: &Message) -> AuthorKind {
        match papo_sdk_ui::AuthorIdentity::for_message(message) {
            papo_sdk_ui::AuthorIdentity::External(_) | papo_sdk_ui::AuthorIdentity::App => {
                AuthorKind::App
            }
            _ => AuthorKind::Person,
        }
    }
}

/// What a message row shows, read from the message and its neighbour.
#[derive(Hash)]
pub(super) struct Parts<'a> {
    pub(super) name: String,
    /// Whether the APP badge follows the name.
    pub(super) author: AuthorKind,
    /// The colour of the author's role their name takes (§4, Role colours), as 8-bit sRGB;
    /// none for an author without a coloured role, or one bridged from elsewhere.
    pub(super) name_colour: Option<[u8; 3]>,
    /// The photo the author's avatar shows, once landed.
    pub(super) photo: Option<AvatarPhoto>,
    pub(super) time: String,
    /// The message's source, which its content is parsed from: the content
    /// changes with it.
    pub(super) body: &'a str,
    /// The names its mentions show.
    pub(super) mentions: Vec<Option<String>>,
    /// What its custom emoji draw as, in order: the row redraws as their images land.
    pub(super) emoji: Vec<EmojiLook>,
    /// It continues the group above: no header, the within-group distance.
    pub(super) continued: bool,
    /// Without avatars, the time column shows the time once per minute.
    pub(super) show_time: bool,
    pub(super) highlight: Highlight,
    /// When it was edited, as the wire says it.
    pub(super) edited_at: Option<&'a str>,
    /// The reading boundary over the distance above it.
    pub(super) boundary: Option<Boundary>,
    /// An unsent message of yours: where its send stands.
    pub(super) sending: Option<SendState>,
    /// The reply line over it.
    pub(super) reply: Option<ReplyLine>,
    /// Your edit or deletion of it in flight, by its local identity.
    pub(super) change: Option<(Uuid, ChangeState)>,
    /// Its hover bar: a message from history has one.
    pub(super) bar: Option<Bar>,
    /// Its reaction chips, and whether the add chip ends them.
    pub(super) chips: Vec<Chip>,
    pub(super) add_chip: bool,
}

/// Where a row's message comes from.
#[derive(Clone, Copy)]
pub(super) enum Origin<'a> {
    /// The channel's history, with your edit or deletion of it in flight:
    /// the row reports where it is, for the anchor and Ctrl+A, and takes
    /// keyboard focus.
    History(Option<&'a Operation>),
    /// A local echo of yours, with where its send stands (none once sent).
    /// It is no anchor: the SDK knows no such message yet.
    Echo(Option<SendState>),
}

/// The message a row draws.
pub(super) struct RowMessage<'a> {
    /// The message's ID, or an echo's local identity.
    pub(super) id: Uuid,
    pub(super) message: &'a Message,
    pub(super) content: &'a MessageContent,
    /// Its original, when it replies.
    pub(super) reply: Option<&'a ReplyOriginal>,
    pub(super) origin: Origin<'a>,
}

/// What the row of `row_message` shows, and the content it draws (an edit
/// in flight's text in place of the message's).
pub(super) fn parts<'a>(
    open: &'a OpenTimeline,
    row_message: &RowMessage<'a>,
    previous: Option<&Message>,
    style: &Style,
    looks: &EmojiLooks,
) -> (Parts<'a>, &'a MessageContent) {
    let RowMessage {
        id,
        message,
        content,
        reply,
        origin,
    } = *row_message;
    let layout = style.layout;
    let boundary = open.reading.boundary(id, style.hourglass);
    // Only the divider, held for the visit, splits a group: the block's
    // edges move as the SDK covers what is read, and a split that moved
    // with them would move rows.
    let splits = boundary == Some(Boundary::NewMessages);
    let continued = layout.grouped && !splits && continues(previous, message);
    let at_us = created_us(message);
    let show_time = match previous {
        Some(previous) if !layout.has_avatars() => {
            let minute = |at_us: Option<i64>| at_us.map(|at_us| style.time.minute_of(at_us));
            minute(created_us(previous)) != minute(at_us)
        }
        _ => true,
    };
    let (sending, history) = match origin {
        Origin::Echo(state) => (state, false),
        Origin::History(_) => (None, true),
    };
    let me = open.key.account.user();
    let change = history.then(|| open.changes.get(id)).flatten();
    let line = reply.map(|original| {
        let text = original_text(original, open);
        let author = message
            .author_id
            .as_deref()
            .and_then(|id| Uuid::parse_str(id).ok());
        ReplyLine {
            photo: match &text {
                OriginalText::Message {
                    avatar: Some(avatar),
                    ..
                } => style.avatars.get(open.key.account, avatar).cloned(),
                _ => None,
            },
            emoji: match &text {
                OriginalText::Message { emoji, .. } => looks.of(open.key.account, emoji),
                _ => Vec::new(),
            },
            pinged: author.is_none_or(|author| !text.by(author)),
            jump: match original {
                ReplyOriginal::Held { id, .. } => Some(*id),
                _ => None,
            },
            original: text,
        }
    });
    let attention = attention(message, reply, me);
    let flashing = open.flash.is_some_and(|(flash, _)| flash == id);
    let highlight = if style.selected == Some(id) || flashing {
        Highlight::Selected
    } else if attention.mentions_you || attention.mentions_everyone || attention.replies_to_you {
        Highlight::Mention
    } else {
        Highlight::None
    };
    // An edit in flight shows its own text.
    let edit = change.and_then(|change| change.edit.as_ref());
    let content = edit.map_or(content, |(_, parsed)| parsed.as_ref());
    // Read once for the bar and the chips: the queue is scanned per chip.
    let reactions = match origin {
        Origin::History(_) => reaction_chips(message, &style.reacting.outgoing),
        Origin::Echo(_) => Vec::new(),
    };
    let parts = Parts {
        name: author_name(message, open.resources.as_deref()),
        author: AuthorKind::of(message),
        name_colour: author_colour(message, open.resources.as_deref()),
        photo: style.avatars.of_message(open.key.account, message).cloned(),
        time: at_us.map_or_else(String::new, |at_us| style.time.time_label(at_us)),
        // An edit in flight's text stands for it: the row is redrawn when
        // it changes.
        body: edit.map_or_else(
            || message.content.as_deref().unwrap_or_default(),
            |(text, _)| text.as_str(),
        ),
        mentions: mention_names(content, open.resources.as_deref()),
        emoji: looks.of_content(open.key.account, content),
        continued,
        show_time,
        highlight,
        edited_at: message.edited_at.as_deref(),
        boundary,
        sending,
        reply: line,
        change: change.map(|change| (change.local, change.state)),
        bar: match origin {
            Origin::History(pending) => {
                Some(bar(open, id, message, pending, &reactions, style, looks))
            }
            Origin::Echo(_) => None,
        },
        chips: chips(open, id, &reactions, style, looks),
        add_chip: false,
    };
    // The add chip is offered where the bar offers reacting.
    let parts = Parts {
        add_chip: parts.bar.as_ref().is_some_and(|bar| !bar.emoji.is_empty()),
        ..parts
    };
    (parts, content)
}

/// What message `id`'s hover bar offers this account.
fn bar(
    open: &OpenTimeline,
    id: Uuid,
    message: &Message,
    pending: Option<&Operation>,
    chips: &[ReactionChip],
    style: &Style,
    looks: &EmojiLooks,
) -> Bar {
    let reacting = &style.reacting;
    let actions = message_actions(
        message,
        pending,
        open.pins.pinned(id),
        open.key.account.user(),
        reacting.capabilities,
    );
    // A message you may not react to has no strip, so no More emoji either.
    let stretched = reacting
        .stretched
        .filter(|_| actions.react)
        .and_then(|(on, chosen)| (on == id).then_some(chosen));
    let emoji = if actions.react {
        let shown = if stretched.is_some() {
            reacting.quick.len()
        } else {
            BAR_REACTIONS
        };
        reacting
            .quick
            .iter()
            .take(shown)
            .filter_map(|emoji| {
                let mine = chips.iter().any(|chip| chip.mine && chip.emoji == *emoji);
                Some((reacting.shown(emoji)?.drawn(open.key.account, looks), mine))
            })
            .collect()
    } else {
        Vec::new()
    };
    Bar {
        emoji,
        stretched,
        reply: actions.reply,
        edit: actions.edit,
    }
}

/// Message `id`'s reaction chips, whether this account may toggle each
/// now, and who reacted with each, once read.
fn chips(
    open: &OpenTimeline,
    id: Uuid,
    chips: &[ReactionChip],
    style: &Style,
    looks: &EmojiLooks,
) -> Vec<Chip> {
    let reacting = &style.reacting;
    let list = open.reactors.get(id, chips).filter(|list| list.started);
    chips
        .iter()
        .filter_map(|chip| {
            let shown = reacting.shown(&chip.emoji)?.drawn(open.key.account, looks);
            Some(Chip {
                toggles: chip.can_toggle(reacting.capabilities),
                who: list.map(|list| who(open, list, chip, &shown.name)),
                reaction: chip.clone(),
                shown,
            })
        })
        .collect()
}

/// "Lia, Yuki and 2 others reacted with 🧀": the first two people read
/// whose names are known (you first), and the chip's count.
fn who(open: &OpenTimeline, list: &ReactorList, chip: &ReactionChip, emoji: &str) -> String {
    let resources = open.resources.as_deref();
    let names: Vec<String> = list
        .reactors
        .rows(Some(&chip.emoji))
        .iter()
        .filter_map(|reactor| {
            if reactor.you {
                return Some(strings::reaction_you().to_owned());
            }
            let user = resources?.users.get(reactor.user)?;
            display_name(user.nickname.as_deref(), user.username.as_deref()).map(str::to_owned)
        })
        .take(2)
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    strings::reaction_who(&names, chip.count, emoji)
}

/// What message `id`'s custom emoji draw as: moving where all do, or where it is pointed at.
pub(super) fn row_emoji(style: &Style, id: Uuid) -> EmojiLooks {
    let pointed = style.pointed.contains(&Some(id));
    style.emoji.moving(style.emoji.is_moving() || pointed)
}
