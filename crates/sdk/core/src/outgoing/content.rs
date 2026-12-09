//! Immutable outgoing message inputs, staged attachment references and draft bindings; persistence and dispatch live elsewhere.

use crate::{AttachmentEdit, Uuid};
use papo_api::wire::EmbedInput;
use serde::{Deserialize, Serialize};

/// Largest attachment the SDK stages or sends, in bytes (100 MiB). The backend states no limit, so
/// clients show this one; the backend's own body cap (110 MiB) sits above it.
pub const MAX_ATTACHMENT_BYTES: u64 = 100 * 1024 * 1024;
/// Most bytes all attachments of one message may total (100 MiB).
pub const MAX_MESSAGE_ATTACHMENT_BYTES: u64 = 100 * 1024 * 1024;
/// Most files one message may carry.
pub const MAX_ATTACHMENTS_PER_MESSAGE: usize = 10;
/// Largest video the SDK stages as an editable source, in bytes (1 GiB): over
/// [`MAX_ATTACHMENT_BYTES`] it is sent only as the result of an edit that trims or fits it.
pub const MAX_EDITABLE_VIDEO_BYTES: u64 = 1024 * 1024 * 1024;

/// An authoritative remote ID or an earlier operation's eventual message ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageTarget {
    /// An existing backend message.
    Remote(Uuid),
    /// A preceding create operation in this account and channel.
    Local(Uuid),
}

mod staged;
pub use staged::StagedAttachment;

/// Payload state of an [`OutgoingAttachment`].
///
/// Committed operations and loaded drafts carry [`Self::Staged`] references (or [`Self::Released`]
/// after `Sent`) instead of materializing whole-file byte vectors in memory.
#[derive(Clone, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum OutgoingAttachmentContent {
    /// Caller-supplied in-memory bytes; staged into the account's content-addressed directory
    /// during `save_draft` or `enqueue` and never stored in SQLite or retained in snapshots.
    Bytes(#[serde(with = "encoded")] Vec<u8>),
    /// Immutable staged blob in this account's durable staging directory.
    /// Never serialized into SQLite payloads; durable references live in the `files` column.
    #[serde(skip)]
    Staged(StagedAttachment),
    /// A file still being copied into staging ([`super::OutgoingService::begin_staging`]).
    /// Only an enqueue takes it (the message waits as Preparing); a draft refuses it.
    #[serde(skip)]
    Pending(super::PendingAttachment),
    /// Metadata retained on a confirmed `Sent` receipt after its staged blob was released.
    #[default]
    Released,
}

/// Attachment input or committed metadata. Names are multipart names; embed `attachment_name`
/// references must match them exactly. Never retains a caller path or platform handle.
#[derive(Clone, Serialize, Deserialize)]
pub struct OutgoingAttachment {
    /// Original filename, without a path.
    pub filename: String,
    #[serde(default)]
    content: OutgoingAttachmentContent,
    /// What the sender chose to do to the file at send time; the staged bytes stay the original.
    #[serde(default, skip_serializing_if = "AttachmentEdit::is_identity")]
    edit: AttachmentEdit,
    /// Sent as a spoiler: readers see it hidden until they reveal it. Kept with the durable
    /// operation (unlike `edit`, which an enqueue applies), so a dispatch after a restart still
    /// marks it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    spoiler: bool,
    /// The edit whose bytes the content already holds ([`Self::from_prepared`]): an enqueue
    /// only renames it, and refuses an edit since changed to write other bytes (the original is
    /// not at hand to write them from). Never stored: a preparation does not outlive the
    /// process.
    #[serde(skip)]
    prepared: Option<AttachmentEdit>,
    /// The preparation's report once it is ready, for the name's extension (a re-encode writes
    /// MP4). Never stored, as `prepared`.
    #[serde(skip)]
    prepared_report: Option<std::sync::Arc<std::sync::OnceLock<super::PreparedReport>>>,
    /// Private selected-expression provenance; the ordinary staged payload remains its send source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owned_gif: Option<crate::expressions::owned::Origin>,
}

impl OutgoingAttachment {
    /// Creates an attachment from caller-supplied in-memory bytes.
    ///
    /// Enqueue and draft saves stage these bytes through the same incremental content-addressed
    /// pipeline used by [`crate::OutgoingService::stage_attachment`].
    #[must_use]
    pub fn from_bytes(filename: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            filename: filename.into(),
            content: OutgoingAttachmentContent::Bytes(bytes),
            edit: AttachmentEdit::default(),
            spoiler: false,
            prepared: None,
            prepared_report: None,
            owned_gif: None,
        }
    }

    /// Creates an attachment from an already-staged account-owned blob reference.
    #[must_use]
    pub fn from_staged(filename: impl Into<String>, staged: StagedAttachment) -> Self {
        Self {
            filename: filename.into(),
            content: OutgoingAttachmentContent::Staged(staged),
            edit: AttachmentEdit::default(),
            spoiler: false,
            prepared: None,
            prepared_report: None,
            owned_gif: None,
        }
    }

    /// Creates an attachment from a file still being copied into staging. A message holding one
    /// is committed at once and waits as Preparing until every file is ready.
    #[must_use]
    pub fn from_pending(filename: impl Into<String>, pending: super::PendingAttachment) -> Self {
        Self {
            filename: filename.into(),
            content: OutgoingAttachmentContent::Pending(pending),
            edit: AttachmentEdit::default(),
            spoiler: false,
            prepared: None,
            prepared_report: None,
            owned_gif: None,
        }
    }

    /// Creates an attachment from a preparation of `edit` ([`super::PreparedAttachment`]), or
    /// `None` when the preparation writes other bytes than `edit` does (it is stale: prepare
    /// again). The message waits as Preparing until the preparation ends, and its enqueue applies
    /// only the edit's name.
    #[must_use]
    pub fn from_prepared(
        filename: impl Into<String>,
        prepared: &super::PreparedAttachment,
        edit: AttachmentEdit,
    ) -> Option<Self> {
        prepared.edit().writes_same_bytes(&edit).then(|| Self {
            filename: filename.into(),
            content: OutgoingAttachmentContent::Pending(prepared.output().clone()),
            edit,
            spoiler: false,
            prepared: Some(edit),
            prepared_report: Some(prepared.report_cell()),
            owned_gif: None,
        })
    }

    /// The copy in progress, when constructed with [`Self::from_pending`].
    #[must_use]
    pub const fn pending(&self) -> Option<&super::PendingAttachment> {
        match &self.content {
            OutgoingAttachmentContent::Pending(pending) => Some(pending),
            _ => None,
        }
    }

    /// The edit applied when the message is enqueued; the default sends the bytes unchanged.
    #[must_use]
    pub const fn edit(&self) -> &AttachmentEdit {
        &self.edit
    }

    /// Whether it is sent as a spoiler.
    #[must_use]
    pub const fn spoiler(&self) -> bool {
        self.spoiler
    }

    /// Sends it as a spoiler (`true`) or not. A file an embed shows cannot be one: the message
    /// is refused at enqueue ([`super::OutgoingError::InvalidInput`]), as the server refuses it.
    #[must_use]
    pub const fn with_spoiler(mut self, spoiler: bool) -> Self {
        self.spoiler = spoiler;
        self
    }

    /// Records the edit for this attachment. It travels with the draft and takes effect at
    /// enqueue; until then the staged original is untouched and the edit can change or be undone.
    #[must_use]
    pub const fn with_edit(mut self, edit: AttachmentEdit) -> Self {
        self.edit = edit;
        self
    }

    /// The edit whose bytes the content already holds ([`Self::from_prepared`]).
    pub(super) const fn prepared_edit(&self) -> Option<&AttachmentEdit> {
        self.prepared.as_ref()
    }

    /// What its preparation came to, once ready.
    pub(super) fn prepared_report(&self) -> Option<super::PreparedReport> {
        self.prepared_report.as_ref()?.get().copied()
    }

    /// Replaces a staged file waiting for an export edit with that edit's preparation: the
    /// message then waits as Preparing.
    pub(super) fn set_prepared(&mut self, prepared: &super::PreparedAttachment) {
        self.content = OutgoingAttachmentContent::Pending(prepared.output().clone());
        self.prepared = Some(self.edit);
        self.prepared_report = Some(prepared.report_cell());
    }

    pub(super) fn take_edit(&mut self) -> AttachmentEdit {
        std::mem::take(&mut self.edit)
    }

    /// Payload state (inline caller bytes, staged blob reference, or released after `Sent`).
    #[must_use]
    pub const fn content(&self) -> &OutgoingAttachmentContent {
        &self.content
    }

    /// Inline caller bytes, when constructed with [`Self::from_bytes`] and not yet committed.
    /// Committed operations and loaded drafts always return `None`.
    #[must_use]
    pub fn inline_bytes(&self) -> Option<&[u8]> {
        match &self.content {
            OutgoingAttachmentContent::Bytes(bytes) => Some(bytes.as_slice()),
            OutgoingAttachmentContent::Staged(_)
            | OutgoingAttachmentContent::Pending(_)
            | OutgoingAttachmentContent::Released => None,
        }
    }

    /// Immutable staged blob reference, when staged or loaded from durable state.
    #[must_use]
    pub const fn staged(&self) -> Option<&StagedAttachment> {
        match &self.content {
            OutgoingAttachmentContent::Staged(staged) => Some(staged),
            OutgoingAttachmentContent::Bytes(_)
            | OutgoingAttachmentContent::Pending(_)
            | OutgoingAttachmentContent::Released => None,
        }
    }

    /// True after a confirmed `Sent` receipt released the staged blob reference.
    #[must_use]
    pub const fn is_released(&self) -> bool {
        matches!(self.content, OutgoingAttachmentContent::Released)
    }

    /// Known byte size of inline or staged payload; zero while pending and once released.
    #[must_use]
    pub const fn size_bytes(&self) -> u64 {
        match &self.content {
            OutgoingAttachmentContent::Bytes(bytes) => bytes.len() as u64,
            OutgoingAttachmentContent::Staged(staged) => staged.size_bytes(),
            OutgoingAttachmentContent::Pending(_) | OutgoingAttachmentContent::Released => 0,
        }
    }

    pub(super) fn take_content(&mut self) -> OutgoingAttachmentContent {
        std::mem::take(&mut self.content)
    }

    pub(super) fn set_staged(&mut self, staged: StagedAttachment) {
        self.content = OutgoingAttachmentContent::Staged(staged);
    }

    pub(super) fn release(&mut self) {
        self.content = OutgoingAttachmentContent::Released;
        self.owned_gif = None;
    }

    pub(crate) fn owned_gif_origin(&self) -> Option<&crate::expressions::owned::Origin> {
        self.owned_gif.as_ref()
    }

    pub(crate) fn owned_gif_origin_mut(
        &mut self,
    ) -> Option<&mut crate::expressions::owned::Origin> {
        self.owned_gif.as_mut()
    }

    pub(crate) fn set_owned_gif_origin(&mut self, origin: crate::expressions::owned::Origin) {
        self.owned_gif = Some(origin);
    }
}

/// The exact creation payload, independent of any native composer.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct OutgoingMessage {
    /// Canonical backend text, including any caller-bound mention encoding.
    pub content: String,
    /// Existing or locally queued message being replied to.
    pub reply_to: Option<MessageTarget>,
    /// Custom embed inputs; authoritative validation remains on the backend.
    pub embeds: Vec<EmbedInput>,
    /// Immutable multipart files in order.
    pub attachments: Vec<OutgoingAttachment>,
    /// Optional GIF selection bound to this exact durable message; recents change only in Sent commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gif: Option<crate::Gif>,
    /// The emoji the text uses, as the account's emoji count keeps them (a custom emoji's ID,
    /// a Unicode emoji's glyph), each use once, at most [`MAX_EMOJI_PER_MESSAGE`]. Counted in
    /// the Sent commit, as a confirmed reaction is; the client finds them in what it sends.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emoji: Vec<String>,
}

/// The most emoji one message counts toward the account's emoji use.
pub const MAX_EMOJI_PER_MESSAGE: usize = 64;

/// Durable composer state; bindings retain canonical user IDs, never display-name lookup results.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct DraftBody {
    /// Text, reply, embed and file state to restore verbatim.
    pub message: OutgoingMessage,
    /// Bound mention user IDs; clients own editing offsets and native text controls.
    pub mentions: Vec<Uuid>,
}

/// A FULL-committed channel draft. Revisions increase even across deletion/clearing.
#[derive(Clone)]
pub struct Draft {
    /// Optimistic revision used by enqueue and conditional Sent clearing.
    pub revision: u64,
    /// Immutable draft value.
    pub body: DraftBody,
    /// Caller-supplied Unix microseconds, never used to order sends.
    pub updated_at_us: i64,
}

/// One ordered mutation. A local target becomes an explicit persisted dependency.
#[derive(Clone, Serialize, Deserialize)]
pub enum OperationKind {
    /// Send one multipart message.
    Message(OutgoingMessage),
    /// Replace message content/custom embeds; does not alter another composer draft.
    Edit {
        /// Authoritative message or an earlier local create.
        target: MessageTarget,
        /// Replacement canonical text.
        content: String,
        /// Replacement custom embeds, if supplied.
        embeds: Option<Vec<EmbedInput>>,
    },
    /// Delete an existing or locally queued message.
    Delete {
        /// Message whose creation must have completed.
        target: MessageTarget,
    },
    /// Set this account's reaction membership; backend totals remain authoritative.
    Reaction {
        /// Message whose creation must have completed.
        target: MessageTarget,
        /// Custom emoji UUID, mutually exclusive with unicode.
        emoji_id: Option<Uuid>,
        /// Unicode emoji, mutually exclusive with `emoji_id`.
        unicode: Option<String>,
        /// Add when true, remove when false.
        add: bool,
    },
}

impl OutgoingMessage {
    pub(crate) fn validate(&self) -> Result<(), super::OutgoingError> {
        self.validate_holding(Holding::Message)
    }

    /// [`Self::validate`] for a draft: it may also keep an oversized video source before its
    /// trim or size is chosen, so the attachment survives a relaunch; Send still needs one.
    pub(crate) fn validate_draft(&self) -> Result<(), super::OutgoingError> {
        self.validate_holding(Holding::Draft)
    }

    fn validate_holding(&self, holding: Holding) -> Result<(), super::OutgoingError> {
        if let Some(gif) = &self.gif {
            gif.validate()
                .map_err(|_| super::OutgoingError::InvalidInput)?;
            if self.content != gif.url {
                return Err(super::OutgoingError::InvalidInput);
            }
        }
        validate_text(&self.content)?;
        validate_emoji(&self.emoji)?;
        validate_attachments(&self.attachments, holding)?;
        validate_spoilers(&self.attachments, &self.embeds)
    }

    /// The 0-based indices of the files sent as spoilers, in multipart order, as the server
    /// takes them (`spoiler_attachments`); none when no file is one.
    pub(crate) fn spoiler_indices(&self) -> Vec<usize> {
        self.attachments
            .iter()
            .enumerate()
            .filter(|(_, file)| file.spoiler)
            .map(|(index, _)| index)
            .collect()
    }
}

/// What holds the attachments being validated.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holding {
    /// A message to send: an oversized source only with an edit that trims or fits it.
    Message,
    /// A draft: an oversized source with or without its edit yet.
    Draft,
}

/// A message's counted emoji: at most [`MAX_EMOJI_PER_MESSAGE`], each a short nonempty key.
fn validate_emoji(emoji: &[String]) -> Result<(), super::OutgoingError> {
    let bad = |key: &String| key.is_empty() || key.chars().count() > 64;
    if emoji.len() > MAX_EMOJI_PER_MESSAGE || emoji.iter().any(bad) {
        return Err(super::OutgoingError::InvalidInput);
    }
    Ok(())
}

/// A file an embed shows as its thumbnail or image (`attachment_name`) cannot also be a
/// spoiler: the server refuses the message, which would leave it stranded in the queue.
fn validate_spoilers(
    attachments: &[OutgoingAttachment],
    embeds: &[EmbedInput],
) -> Result<(), super::OutgoingError> {
    let shown_by_embed = |name: &str| {
        embeds.iter().any(|embed| {
            [&embed.thumbnail, &embed.image]
                .into_iter()
                .flatten()
                .any(|media| media.attachment_name.as_deref() == Some(name))
        })
    };
    if attachments
        .iter()
        .any(|file| file.spoiler && shown_by_embed(&file.filename))
    {
        return Err(super::OutgoingError::InvalidInput);
    }
    Ok(())
}

fn validate_text(content: &str) -> Result<(), super::OutgoingError> {
    if content.chars().count() > 8192 {
        return Err(super::OutgoingError::InvalidInput);
    }
    Ok(())
}

fn validate_attachments(
    attachments: &[OutgoingAttachment],
    holding: Holding,
) -> Result<(), super::OutgoingError> {
    if attachments.len() > MAX_ATTACHMENTS_PER_MESSAGE {
        return Err(super::OutgoingError::InvalidInput);
    }
    let mut total_bytes: u64 = 0;
    for file in attachments {
        if file.filename.is_empty() || file.filename.contains(['/', '\\', '\r', '\n', '\0']) {
            return Err(super::OutgoingError::InvalidInput);
        }
        if file.is_released() {
            return Err(super::OutgoingError::InvalidInput);
        }
        let size = file.size_bytes();
        // An oversized video source goes in a message only with an edit that trims or fits it
        // (a draft keeps it either way), and counts once prepared: the message's own
        // validation then sees the prepared file's size.
        if size > MAX_ATTACHMENT_BYTES {
            let source = file
                .staged()
                .is_some_and(StagedAttachment::needs_preparation)
                && (file.edit.exports() || holding == Holding::Draft)
                && size <= super::files::MAX_SOURCE_BYTES;
            if !source {
                return Err(super::OutgoingError::InvalidInput);
            }
            continue;
        }
        total_bytes = total_bytes
            .checked_add(size)
            .ok_or(super::OutgoingError::InvalidInput)?;
        if total_bytes > MAX_MESSAGE_ATTACHMENT_BYTES {
            return Err(super::OutgoingError::InvalidInput);
        }
    }
    Ok(())
}

fn validate_reaction(
    has_custom_emoji: bool,
    unicode: Option<&str>,
) -> Result<(), super::OutgoingError> {
    if has_custom_emoji == unicode.is_some() {
        return Err(super::OutgoingError::InvalidInput);
    }
    if unicode.is_some_and(|text| text.is_empty() || text.chars().count() > 16) {
        return Err(super::OutgoingError::InvalidInput);
    }
    Ok(())
}

impl OperationKind {
    pub(super) fn target(&self) -> Option<MessageTarget> {
        match self {
            Self::Message(message) => message.reply_to,
            Self::Edit { target, .. } | Self::Delete { target } | Self::Reaction { target, .. } => {
                Some(*target)
            }
        }
    }
    pub(super) fn dependency(&self) -> Option<Uuid> {
        match self.target() {
            Some(MessageTarget::Local(id)) => Some(id),
            _ => None,
        }
    }
    pub(super) fn validate(&self) -> Result<(), super::OutgoingError> {
        match self {
            Self::Message(message) => message.validate(),
            Self::Edit { content, .. } => validate_text(content),
            Self::Delete { .. } => Ok(()),
            Self::Reaction {
                emoji_id, unicode, ..
            } => validate_reaction(emoji_id.is_some(), unicode.as_deref()),
        }
    }
}

mod encoded {
    //! Compact immutable bytes in public DTO serialization; never formats or logs file contents.
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        STANDARD
            .decode(String::deserialize(deserializer)?)
            .map_err(|_| serde::de::Error::custom("invalid attachment bytes"))
    }
}
