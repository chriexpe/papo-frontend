//! Foreign draft and outbox payload translation; attachment ownership stays in SDK capabilities.

use crate::{
    attachment_edit::FfiAttachmentEdit,
    attachments::{FfiPendingAttachment, FfiPreparedAttachment, FfiStagedAttachment},
    error::FfiError,
    expressions::FfiGif,
    identity::parse_uuid,
    outgoing_attachment_records::FfiObservedAttachment,
    outgoing_embed::FfiEmbedInput,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Exact server message or an earlier local operation whose backend identity is unresolved.
#[derive(Clone, uniffi::Enum)]
pub enum FfiMessageTarget {
    /// A confirmed backend message.
    Remote {
        /// Backend message UUID.
        id: String,
    },
    /// An earlier operation in this same account and channel.
    Local {
        /// Caller-chosen local operation UUID, resolved only by the SDK.
        id: String,
    },
}

impl TryFrom<FfiMessageTarget> for sdk::MessageTarget {
    type Error = FfiError;
    fn try_from(v: FfiMessageTarget) -> Result<Self, Self::Error> {
        Ok(match v {
            FfiMessageTarget::Remote { id } => Self::Remote(parse_uuid(&id)?),
            FfiMessageTarget::Local { id } => Self::Local(parse_uuid(&id)?),
        })
    }
}
impl From<sdk::MessageTarget> for FfiMessageTarget {
    fn from(v: sdk::MessageTarget) -> Self {
        match v {
            sdk::MessageTarget::Remote(id) => Self::Remote { id: id.to_string() },
            sdk::MessageTarget::Local(id) => Self::Local { id: id.to_string() },
        }
    }
}

/// Explicit source capabilities or metadata-only observations, never file-sized byte arrays or URIs.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAttachmentPayload {
    /// An explicitly owned staged source, captured at admission.
    Staged {
        /// Owned immutable SDK staging capability.
        file: Arc<FfiStagedAttachment>,
    },
    /// An explicitly owned unfinished copy or preparation output.
    Pending {
        /// Owned SDK copy/preparation handle.
        file: Arc<FfiPendingAttachment>,
    },
    /// An explicitly owned preparation whose original edit provenance must be retained.
    Prepared {
        /// Original SDK preparation with its already-applied edit evidence.
        file: Arc<FfiPreparedAttachment>,
    },
    /// An original SDK attachment returned in a draft/composer or explicitly captured for an action.
    /// Retains source ownership and preparation provenance until the owner releases it.
    Snapshot {
        /// Original retained SDK attachment, including private preparation provenance.
        file: Arc<crate::attachment_snapshot::FfiAttachmentSnapshot>,
    },
    /// Presentation facts from an operation, with no source ownership or permission to resend.
    Observed {
        /// Availability and size at the observed publication, without an attachment capability.
        metadata: FfiObservedAttachment,
    },
    /// No source remains available in this retained draft or attachment snapshot.
    Released,
    /// A future SDK representation that this binding cannot safely admit again.
    Unsupported,
}

/// Attachment name, edit intent and spoiler flag with either an owned source or observed metadata.
#[derive(Clone, uniffi::Record)]
pub struct FfiOutgoingAttachment {
    /// Exact multipart filename, including any authored embed reference to this attachment.
    pub filename: String,
    /// Source capability for an action, or non-owning metadata for a presentation row.
    pub payload: FfiAttachmentPayload,
    /// Original SDK attachment edit intent; snapshot provenance decides whether it can be applied.
    pub edit: FfiAttachmentEdit,
    /// Whether the message sends this attachment as a spoiler.
    pub spoiler: bool,
}

impl TryFrom<FfiOutgoingAttachment> for sdk::OutgoingAttachment {
    type Error = FfiError;
    fn try_from(value: FfiOutgoingAttachment) -> Result<Self, Self::Error> {
        let edit: sdk::AttachmentEdit = value.edit.try_into()?;
        let attachment = match value.payload {
            FfiAttachmentPayload::Staged { file } => {
                Self::from_staged(value.filename, file.capture()?).with_edit(edit)
            }
            FfiAttachmentPayload::Pending { file } => {
                Self::from_pending(value.filename, file.capture()?).with_edit(edit)
            }
            FfiAttachmentPayload::Prepared { file } => {
                Self::from_prepared(value.filename, &file.capture()?, edit)
                    .ok_or(FfiError::InvalidInput)?
            }
            FfiAttachmentPayload::Snapshot { file } => {
                let mut original = file.capture()?.with_edit(edit);
                original.filename = value.filename;
                original
            }
            FfiAttachmentPayload::Observed { .. }
            | FfiAttachmentPayload::Released
            | FfiAttachmentPayload::Unsupported => return Err(FfiError::InvalidInput),
        };
        Ok(attachment.with_spoiler(value.spoiler))
    }
}

impl From<&sdk::OutgoingAttachment> for FfiOutgoingAttachment {
    fn from(value: &sdk::OutgoingAttachment) -> Self {
        let payload = match value.content() {
            sdk::OutgoingAttachmentContent::Staged(_)
            | sdk::OutgoingAttachmentContent::Pending(_) => FfiAttachmentPayload::Snapshot {
                file: crate::attachment_snapshot::FfiAttachmentSnapshot::from_sdk(value.clone()),
            },
            sdk::OutgoingAttachmentContent::Released => FfiAttachmentPayload::Released,
            _ => FfiAttachmentPayload::Unsupported,
        };
        Self {
            filename: value.filename.clone(),
            payload,
            edit: (*value.edit()).into(),
            spoiler: value.spoiler(),
        }
    }
}

impl FfiOutgoingAttachment {
    /// Translates presentation facts without cloning an SDK staging or pending capability.
    pub(crate) fn observed(value: &sdk::OutgoingAttachment) -> Self {
        Self {
            filename: value.filename.clone(),
            payload: FfiAttachmentPayload::Observed {
                metadata: value.into(),
            },
            edit: (*value.edit()).into(),
            spoiler: value.spoiler(),
        }
    }
}

/// Typed message data. Draft/composer snapshots retain owned sources; observed operations do not.
#[derive(Clone, uniffi::Record)]
pub struct FfiOutgoingMessage {
    /// Canonical authored message text, including bound mention encoding.
    pub content: String,
    /// Exact remote message or preceding local operation being replied to.
    pub reply_to: Option<FfiMessageTarget>,
    /// Authored rich embeds with exact attachment-name references.
    pub embeds: Vec<FfiEmbedInput>,
    /// Attachment order and metadata; observed attachment records cannot be admitted as send inputs.
    pub attachments: Vec<FfiOutgoingAttachment>,
    /// Original selected GIF metadata for confirmed-send bookkeeping.
    pub gif: Option<FfiGif>,
    /// Original custom IDs or Unicode glyph uses for confirmed-send bookkeeping.
    pub emoji: Vec<String>,
}

impl TryFrom<FfiOutgoingMessage> for sdk::OutgoingMessage {
    type Error = FfiError;
    fn try_from(v: FfiOutgoingMessage) -> Result<Self, Self::Error> {
        Ok(Self {
            content: v.content,
            reply_to: v.reply_to.map(TryInto::try_into).transpose()?,
            embeds: v.embeds.into_iter().map(Into::into).collect(),
            attachments: v
                .attachments
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            gif: v.gif.map(Into::into),
            emoji: v.emoji,
        })
    }
}
impl From<&sdk::OutgoingMessage> for FfiOutgoingMessage {
    fn from(v: &sdk::OutgoingMessage) -> Self {
        Self {
            content: v.content.clone(),
            reply_to: v.reply_to.map(Into::into),
            embeds: v.embeds.iter().map(Into::into).collect(),
            attachments: v.attachments.iter().map(Into::into).collect(),
            gif: v.gif.as_ref().map(Into::into),
            emoji: v.emoji.clone(),
        }
    }
}

impl FfiOutgoingMessage {
    /// Builds an immutable operation row without retaining attachment sources.
    pub(crate) fn observed(value: &sdk::OutgoingMessage) -> Self {
        Self {
            content: value.content.clone(),
            reply_to: value.reply_to.map(Into::into),
            embeds: value.embeds.iter().map(Into::into).collect(),
            attachments: value
                .attachments
                .iter()
                .map(FfiOutgoingAttachment::observed)
                .collect(),
            gif: value.gif.as_ref().map(Into::into),
            emoji: value.emoji.clone(),
        }
    }
}

/// Durable authored content and the exact mention identities retained by the shared draft.
#[derive(Clone, uniffi::Record)]
pub struct FfiDraftBody {
    /// Authored payload; its attachment handles retain the captured SDK sources.
    pub message: FfiOutgoingMessage,
    /// Backend user UUIDs selected by the authoring model.
    pub mentions: Vec<String>,
}
impl TryFrom<FfiDraftBody> for sdk::DraftBody {
    type Error = FfiError;
    fn try_from(v: FfiDraftBody) -> Result<Self, Self::Error> {
        Ok(Self {
            message: v.message.try_into()?,
            mentions: v
                .mentions
                .iter()
                .map(|id| parse_uuid(id))
                .collect::<Result<_, _>>()?,
        })
    }
}
impl From<&sdk::DraftBody> for FfiDraftBody {
    fn from(v: &sdk::DraftBody) -> Self {
        Self {
            message: (&v.message).into(),
            mentions: v.mentions.iter().map(ToString::to_string).collect(),
        }
    }
}

/// One committed draft revision with independently retained attachment capabilities.
#[derive(Clone, uniffi::Record)]
pub struct FfiDraft {
    /// SDK optimistic revision; compare only within the same account and channel.
    pub revision: u64,
    /// Captured authored content and mention bindings.
    pub body: FfiDraftBody,
    /// Local save timestamp in Unix microseconds.
    pub updated_at_us: i64,
}
impl From<sdk::Draft> for FfiDraft {
    fn from(v: sdk::Draft) -> Self {
        Self {
            revision: v.revision,
            body: (&v.body).into(),
            updated_at_us: v.updated_at_us,
        }
    }
}

/// Typed durable intent; the SDK owns dependency resolution, ordering and dispatch.
#[derive(Clone, uniffi::Enum)]
pub enum FfiOperationKind {
    /// Create a new message from its exact authored payload.
    Message {
        /// Authored content, reply, embeds and captured attachments.
        message: FfiOutgoingMessage,
    },
    /// Replace text and optionally custom embeds on an existing or earlier local message.
    Edit {
        /// Exact message target, never a content/time match.
        target: FfiMessageTarget,
        /// Replacement canonical wire text.
        content: String,
        /// None preserves embeds; an empty list explicitly clears them.
        embeds: Option<Vec<FfiEmbedInput>>,
    },
    /// Delete one exact message according to backend authority.
    Delete {
        /// Existing server message or preceding local operation.
        target: FfiMessageTarget,
    },
    /// Add or remove one custom or Unicode reaction.
    Reaction {
        /// Existing server message or preceding local operation.
        target: FfiMessageTarget,
        /// Custom emoji UUID, mutually exclusive with a Unicode reaction.
        emoji_id: Option<String>,
        /// Unicode reaction text, mutually exclusive with a custom emoji UUID.
        unicode: Option<String>,
        /// True adds the reaction; false removes this account's reaction.
        add: bool,
    },
}
impl TryFrom<FfiOperationKind> for sdk::OperationKind {
    type Error = FfiError;
    fn try_from(v: FfiOperationKind) -> Result<Self, Self::Error> {
        Ok(match v {
            FfiOperationKind::Message { message } => Self::Message(message.try_into()?),
            FfiOperationKind::Edit {
                target,
                content,
                embeds,
            } => Self::Edit {
                target: target.try_into()?,
                content,
                embeds: embeds.map(|items| items.into_iter().map(Into::into).collect()),
            },
            FfiOperationKind::Delete { target } => Self::Delete {
                target: target.try_into()?,
            },
            FfiOperationKind::Reaction {
                target,
                emoji_id,
                unicode,
                add,
            } => Self::Reaction {
                target: target.try_into()?,
                emoji_id: emoji_id.as_deref().map(parse_uuid).transpose()?,
                unicode,
                add,
            },
        })
    }
}
impl From<&sdk::OperationKind> for FfiOperationKind {
    fn from(v: &sdk::OperationKind) -> Self {
        match v {
            sdk::OperationKind::Message(message) => Self::Message {
                message: FfiOutgoingMessage::observed(message),
            },
            sdk::OperationKind::Edit {
                target,
                content,
                embeds,
            } => Self::Edit {
                target: (*target).into(),
                content: content.clone(),
                embeds: embeds
                    .as_ref()
                    .map(|items| items.iter().map(Into::into).collect()),
            },
            sdk::OperationKind::Delete { target } => Self::Delete {
                target: (*target).into(),
            },
            sdk::OperationKind::Reaction {
                target,
                emoji_id,
                unicode,
                add,
            } => Self::Reaction {
                target: (*target).into(),
                emoji_id: emoji_id.map(|id| id.to_string()),
                unicode: unicode.clone(),
                add: *add,
            },
        }
    }
}
