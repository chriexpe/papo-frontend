//! Message row/menu facts consume original SDK payloads and committed outgoing state together.
use crate::{
    capabilities::FfiChannelCapabilitiesState,
    content::{FfiContent, FfiMentionTarget},
    error::FfiError,
    identity::parse_uuid,
    message::FfiMessage,
    outgoing_errors::FfiOutgoingError,
    outgoing_records::FfiOperation,
    reaction_records::FfiReactionEmoji,
    session::FfiSession,
};
use papo_sdk_ui as ui;
use std::sync::Arc;
/// Exact pin action offered by shared message policy.
#[derive(Clone, uniffi::Enum)]
pub enum FfiPinChange {
    /// Offer pinning this message.
    Pin,
    /// Offer removing this message pin.
    Unpin,
    /// A future shared action, never interpreted as permission.
    Unsupported,
}
/// Authorship or moderation mode selected by shared message policy.
#[derive(Clone, uniffi::Enum)]
pub enum FfiDeleteAs {
    /// Delete as the original author.
    Author,
    /// Delete under current moderation capability.
    Moderator,
    /// A future shared deletion mode.
    Unsupported,
}
/// Shared message-menu affordances from exact payload and current capabilities.
#[derive(Clone, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "These are independent shared capability facts, not exclusive states."
)]
pub struct FfiMessageActions {
    /// May offer replying to this message.
    pub reply: bool,
    /// May offer editing this confirmed author-owned message.
    pub edit: bool,
    /// May offer the reaction picker.
    pub react: bool,
    /// May offer the confirmed reactor list.
    pub view_reactions: bool,
    /// Exact pin or unpin action, when offered.
    pub pin: Option<FfiPinChange>,
    /// Author or moderator deletion mode, when offered.
    pub delete: Option<FfiDeleteAs>,
}
impl From<ui::MessageActions> for FfiMessageActions {
    fn from(value: ui::MessageActions) -> Self {
        Self {
            reply: value.reply,
            edit: value.edit,
            react: value.react,
            view_reactions: value.view_reactions,
            pin: value.pin.map(|value| match value {
                ui::PinChange::Pin => FfiPinChange::Pin,
                ui::PinChange::Unpin => FfiPinChange::Unpin,
                _ => FfiPinChange::Unsupported,
            }),
            delete: value.delete.map(|value| match value {
                ui::DeleteAs::Author => FfiDeleteAs::Author,
                ui::DeleteAs::Moderator => FfiDeleteAs::Moderator,
                _ => FfiDeleteAs::Unsupported,
            }),
        }
    }
}
/// Confirmed reaction evidence combined with shared pending-operation state.
#[derive(Clone, uniffi::Record)]
pub struct FfiReactionChip {
    /// Exact custom or Unicode emoji identity.
    pub emoji: FfiReactionEmoji,
    /// Confirmed backend count; pending toggles do not invent a total.
    pub count: u64,
    /// Confirmed membership for the source account.
    pub mine: bool,
    /// A shared outgoing toggle is unresolved.
    pub waiting: bool,
    /// Current shared capability gate for this chip.
    pub can_toggle: bool,
}
/// One coherent set of row, menu and reaction affordances.
#[derive(Clone, uniffi::Record)]
pub struct FfiMessagePresentation {
    /// Source connection epoch validated after reading the evidence.
    pub generation: u64,
    /// Current channel capability evidence.
    pub capabilities: FfiChannelCapabilitiesState,
    /// Shared message-menu actions.
    pub actions: FfiMessageActions,
    /// Shared confirmed reaction chips and pending indicators.
    pub reactions: Vec<FfiReactionChip>,
    /// Original unresolved edit or deletion, when one affects this message.
    pub pending: Option<FfiOperation>,
}
#[uniffi::export]
impl FfiSession {
    /// Coalesces all row/menu policy into one boundary call. Observed outgoing/capability changes
    /// tell the native view when a displayed row needs this recomputed; no profile/history fetch.
    ///
    /// # Errors
    /// Returns a typed outgoing-observation failure, invalid input for a missing or
    /// malformed channel UUID, or a closed/superseded session error if the source
    /// account changes while its evidence is being captured.
    pub async fn message_presentation(
        &self,
        message: Arc<FfiMessage>,
        pinned: Option<bool>,
    ) -> Result<FfiMessagePresentation, FfiOutgoingError> {
        if self.inner.is_closed() {
            return Err(FfiError::Closed.into());
        }
        let generation = self.inner.generation();
        let channel = parse_uuid(
            message
                .inner
                .channel_id
                .as_deref()
                .ok_or(FfiError::InvalidInput)?,
        )?;
        let source = self.inner.outgoing().subscribe().await?;
        let outgoing = Arc::clone(&source.borrow());
        let capabilities = ui::CapabilityService::new(self.inner.clone())
            .channel(channel)
            .map(|value| value.value);
        let known = capabilities.ok();
        let value = ui::message_presentation(
            &message.inner,
            &outgoing,
            pinned,
            self.inner.account().user(),
            known,
        );
        if self.inner.is_closed() {
            return Err(FfiError::Closed.into());
        }
        if self.inner.generation() != generation {
            return Err(FfiError::Superseded.into());
        }
        Ok(FfiMessagePresentation {
            generation: generation.get(),
            capabilities: capabilities.into(),
            actions: value.actions.into(),
            reactions: value
                .reactions
                .into_iter()
                .map(|value| FfiReactionChip {
                    can_toggle: value.can_toggle(known),
                    emoji: value.emoji.into(),
                    count: value.count,
                    mine: value.mine,
                    waiting: value.waiting,
                })
                .collect(),
            pending: value.pending.as_deref().map(Into::into),
        })
    }
}
/// One privacy-aware shared snippet part.
#[derive(Clone, uniffi::Enum)]
pub enum FfiSnippetPart {
    /// Plain text retained by the shared privacy-aware snippet reducer.
    Text {
        /// Display text without hidden spoiler content.
        text: String,
    },
    /// A person or everyone mention for native label rendering.
    Mention {
        /// Exact shared mention identity.
        target: FfiMentionTarget,
    },
    /// A resolved custom emoji with a text fallback.
    CustomEmoji {
        /// Backend emoji UUID.
        id: String,
        /// Original shortcode text for an unavailable image or plain-text renderer.
        raw: String,
    },
    /// Hidden spoiler marker; its original contents are not exposed here.
    Spoiler,
}
/// Shared reply, notification or compact message snippet.
#[derive(Clone, uniffi::Enum)]
pub enum FfiSnippet {
    /// Ordered inline snippet parts after the shared reduction.
    Text {
        /// Display parts, with spoilers represented only by their marker.
        parts: Vec<FfiSnippetPart>,
    },
    /// A GIF whose redundant URL text is hidden by shared presentation policy.
    Gif,
    /// An image attachment placeholder.
    Image,
    /// A video attachment placeholder.
    Video,
    /// An audio attachment placeholder.
    Audio,
    /// An ordinary downloadable attachment.
    File {
        /// Shared filename label.
        name: String,
    },
    /// A link preview without a preferred text or attachment snippet.
    Link {
        /// Shared preview title, when available.
        title: Option<String>,
        /// Shared preview domain, when available.
        domain: Option<String>,
    },
    /// No displayable shared snippet content is available.
    Empty,
}
impl From<ui::Snippet> for FfiSnippet {
    fn from(value: ui::Snippet) -> Self {
        match value {
            ui::Snippet::Text(parts) => FfiSnippet::Text {
                parts: parts
                    .into_iter()
                    .map(|part| match part {
                        ui::SnippetPart::Text(text) => FfiSnippetPart::Text { text },
                        ui::SnippetPart::Mention(target) => FfiSnippetPart::Mention {
                            target: target.into(),
                        },
                        ui::SnippetPart::CustomEmoji { id, raw } => FfiSnippetPart::CustomEmoji {
                            id: id.to_string(),
                            raw,
                        },
                        _ => FfiSnippetPart::Spoiler,
                    })
                    .collect(),
            },
            ui::Snippet::Gif => FfiSnippet::Gif,
            ui::Snippet::Image => FfiSnippet::Image,
            ui::Snippet::Video => FfiSnippet::Video,
            ui::Snippet::Audio => FfiSnippet::Audio,
            ui::Snippet::File { name } => FfiSnippet::File { name },
            ui::Snippet::Link { title, domain } => FfiSnippet::Link { title, domain },
            _ => FfiSnippet::Empty,
        }
    }
}
#[uniffi::export]
impl FfiMessage {
    /// Builds the shared message/reply snippet from this exact payload and parsed content.
    #[must_use]
    pub fn snippet(&self, content: &Arc<FfiContent>) -> FfiSnippet {
        ui::snippet(&self.inner, &content.inner).into()
    }
}
#[uniffi::export]
impl FfiContent {
    /// Returns the shared emoji identities present in this parsed message content.
    #[must_use]
    pub fn emoji_used(&self) -> Vec<String> {
        ui::emoji_used(&self.inner)
    }
}
