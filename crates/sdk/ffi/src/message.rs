//! Immutable message handles and cohesive metadata snapshots; SDK owns message identity and policy.

use std::sync::Arc;

use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;

pub use crate::embed_fields::{
    FfiEmbed, FfiEmbedAuthor, FfiEmbedField, FfiEmbedFooter, FfiEmbedMedia,
};
pub use crate::message_fields::{FfiAttachment, FfiExternalAuthor};

/// Shared immutable SDK payload. Holding this object does not grant access to its media.
#[derive(uniffi::Object)]
pub struct FfiMessage {
    pub(crate) inner: Arc<sdk::Message>,
}

impl FfiMessage {
    pub(crate) fn from_arc(inner: Arc<sdk::Message>) -> Arc<Self> {
        Arc::new(Self { inner })
    }
}

impl From<&sdk::Message> for FfiMessage {
    fn from(value: &sdk::Message) -> Self {
        Self {
            inner: Arc::new(value.clone()),
        }
    }
}

/// Display identity supplied by the shared authorship rule, never inferred from a bridge user.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAuthorIdentity {
    /// A backend person, eligible for profile and member projections.
    Person {
        /// Exact backend person UUID.
        user_id: String,
    },
    /// An external app author with its original source identity.
    External {
        /// Original external source, author identity and display metadata.
        author: FfiExternalAuthor,
    },
    /// A webhook without complete external identity.
    App,
    /// Missing or malformed identity.
    Unavailable,
}

/// Shared avatar ownership. Image reads still require the exact account's media service.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAvatarOwner {
    /// A backend person's image.
    User {
        /// Exact backend person UUID used by the account's avatar resolver.
        user_id: String,
    },
    /// A webhook's image, including a relayed external-author avatar.
    Webhook {
        /// Exact webhook UUID used by the account's avatar resolver.
        webhook_id: String,
    },
    /// A future owner not understood by this binding; never a fallback person.
    Unavailable,
}

impl From<ui::AvatarOwner> for FfiAvatarOwner {
    fn from(value: ui::AvatarOwner) -> Self {
        match value {
            ui::AvatarOwner::User(id) => Self::User {
                user_id: id.to_string(),
            },
            ui::AvatarOwner::Webhook(id) => Self::Webhook {
                webhook_id: id.to_string(),
            },
            _ => Self::Unavailable,
        }
    }
}

/// Confirmed backend reaction total; missing metadata remains missing.
#[derive(Clone, uniffi::Record)]
pub struct FfiReactionTotal {
    /// Custom emoji identity, when supplied.
    pub emoji_id: Option<String>,
    /// Unicode emoji, when supplied.
    pub unicode: Option<String>,
    /// Backend count, without inventing absent evidence.
    pub count: Option<i64>,
}

/// Confirmed reaction membership for this account.
#[derive(Clone, uniffi::Record)]
pub struct FfiOwnReaction {
    /// Backend reaction identity, when supplied.
    pub id: Option<String>,
    /// Custom emoji identity, when supplied.
    pub emoji_id: Option<String>,
    /// Unicode emoji, when supplied.
    pub unicode: Option<String>,
}

/// One message payload and shared display facts in one boundary transfer.
#[derive(Clone, uniffi::Record)]
pub struct FfiMessageView {
    /// Backend identity, unchanged.
    pub id: Option<String>,
    /// Owning channel identity, unchanged.
    pub channel_id: Option<String>,
    /// Wire author identity; use `author` for display ownership.
    pub author_id: Option<String>,
    /// Original wire text, suitable for edit/copy; rendering uses the parsed content object.
    pub content: Option<String>,
    /// Exact timestamp string; never rounded to milliseconds.
    pub created_at: Option<String>,
    /// Exact edit timestamp string.
    pub edited_at: Option<String>,
    /// Original reply identity.
    pub reply_to: Option<String>,
    /// Posting webhook identity, if supplied.
    pub webhook_id: Option<String>,
    /// Shared SDK UI authorship projection.
    pub author: FfiAuthorIdentity,
    /// Shared SDK UI avatar ownership projection.
    pub avatar: Option<FfiAvatarOwner>,
    /// Attachments in server order.
    pub attachments: Option<Vec<FfiAttachment>>,
    /// Embeds in server order; presentation uses the shared link-preview helpers.
    pub embeds: Option<Vec<FfiEmbed>>,
    /// Confirmed totals in server order.
    pub reactions: Option<Vec<FfiReactionTotal>>,
    /// Confirmed own reactions.
    pub own_reactions: Option<Vec<FfiOwnReaction>>,
    /// Whether shared preview policy presents a GIF instead of its redundant URL text.
    pub hides_text: bool,
}

#[uniffi::export]
impl FfiMessage {
    /// Reads the immutable payload and derived facts together, with no network or storage work.
    pub fn snapshot(&self) -> FfiMessageView {
        let value = self.inner.as_ref();
        let author = match ui::AuthorIdentity::for_message(value) {
            ui::AuthorIdentity::Person(id) => FfiAuthorIdentity::Person {
                user_id: id.to_string(),
            },
            ui::AuthorIdentity::External(author) => FfiAuthorIdentity::External {
                author: (&author).into(),
            },
            ui::AuthorIdentity::App => FfiAuthorIdentity::App,
            _ => FfiAuthorIdentity::Unavailable,
        };
        FfiMessageView {
            id: value.id.clone(),
            channel_id: value.channel_id.clone(),
            author_id: value.author_id.clone(),
            content: value.content.clone(),
            created_at: value.created_at.clone(),
            edited_at: value.edited_at.clone(),
            reply_to: value.reply_to.clone(),
            webhook_id: value.webhook_id.clone(),
            author,
            avatar: ui::AvatarOwner::of_message(value).map(Into::into),
            attachments: value
                .attachments
                .as_ref()
                .map(|items| items.iter().map(Into::into).collect()),
            embeds: value
                .embeds
                .as_ref()
                .map(|items| items.iter().map(Into::into).collect()),
            reactions: value.reactions.as_ref().map(|items| {
                items
                    .iter()
                    .map(|reaction| FfiReactionTotal {
                        emoji_id: reaction.emoji_id.clone(),
                        unicode: reaction.unicode.clone(),
                        count: reaction.count,
                    })
                    .collect()
            }),
            own_reactions: value.user_reactions.as_ref().map(|items| {
                items
                    .iter()
                    .map(|reaction| FfiOwnReaction {
                        id: reaction.id.clone(),
                        emoji_id: reaction.emoji_id.clone(),
                        unicode: reaction.unicode.clone(),
                    })
                    .collect()
            }),
            hides_text: ui::hides_text(value),
        }
    }
}
