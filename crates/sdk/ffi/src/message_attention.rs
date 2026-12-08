//! Shared attention and edit-target selection over original message and timeline evidence.

use std::sync::Arc;

use papo_sdk_ui as ui;

use crate::{
    error::FfiError,
    history_records::FfiTimelineError,
    identity::parse_uuid,
    message::FfiMessage,
    session::FfiSession,
    timeline::FfiTimeline,
    timeline_records::{FfiReplyOriginal, FfiTimelineStamp},
};

/// Independent shared reasons a message concerns the captured account.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiMessageAttention {
    /// The message directly mentions this account's user.
    pub mentions_you: bool,
    /// The message mentions everyone.
    pub mentions_everyone: bool,
    /// The supplied held original was authored by this account itself.
    pub replies_to_you: bool,
}

impl From<ui::Attention> for FfiMessageAttention {
    fn from(value: ui::Attention) -> Self {
        Self {
            mentions_you: value.mentions_you,
            mentions_everyone: value.mentions_everyone,
            replies_to_you: value.replies_to_you,
        }
    }
}

/// The shared edit target within an exact displayed timeline publication.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiEditTarget {
    /// Confirmed backend message UUID; never a local outgoing identity.
    pub message_id: String,
    /// Wire text, including the current pending edit and canonical mention tokens.
    pub content: String,
}

impl From<ui::EditTarget> for FfiEditTarget {
    fn from(value: ui::EditTarget) -> Self {
        Self {
            message_id: value.id.to_string(),
            content: value.content,
        }
    }
}

#[uniffi::export]
impl FfiSession {
    /// Computes shared attention facts for this account without fetching the reply original.
    ///
    /// Supply the original carried beside the exact displayed message. Missing, deleted and
    /// local originals prove no reply attention. The shared rule excludes own messages and
    /// preserves external/webhook authorship even when its wire user ID matches this account.
    /// Native presentation chooses highlight precedence; this does not claim a notification.
    /// # Errors
    /// Returns closure of this account capability or a malformed original message identity.
    pub fn message_attention(
        &self,
        message: &Arc<FfiMessage>,
        reply: Option<FfiReplyOriginal>,
    ) -> Result<FfiMessageAttention, FfiError> {
        self.ensure_open()?;
        let reply = reply.map(original).transpose()?;
        Ok(ui::attention(
            &message.inner,
            reply.as_ref(),
            self.inner.account().user(),
        )
        .into())
    }
}

fn original(value: FfiReplyOriginal) -> Result<ui::ReplyOriginal, FfiError> {
    Ok(match value {
        FfiReplyOriginal::Held {
            id,
            message,
            content,
        } => ui::ReplyOriginal::Held {
            id: parse_uuid(&id)?,
            message: Arc::clone(&message.inner),
            content: Arc::clone(&content.inner),
        },
        FfiReplyOriginal::Local { operation_id } => ui::ReplyOriginal::Local {
            local: parse_uuid(&operation_id)?,
        },
        FfiReplyOriginal::Deleted => ui::ReplyOriginal::Deleted,
        FfiReplyOriginal::Unknown => ui::ReplyOriginal::Unknown,
    })
}

#[uniffi::export]
impl FfiTimeline {
    /// Selects the newest editable message in this exact applied window publication.
    ///
    /// Pending edits supply their text; pending deletions and unsent creates are skipped,
    /// while confirmed Sent echoes retain the shared fallback. The native caller decides
    /// whether its viewport is at the newest edge before offering an edit-newest shortcut.
    /// No foreign operation reconstruction, history fetch or read acknowledgment occurs.
    /// # Errors
    /// Returns release, source closure or a stamp from another window or obsolete publication.
    pub fn newest_editable(
        &self,
        stamp: &Arc<FfiTimelineStamp>,
    ) -> Result<Option<FfiEditTarget>, FfiTimelineError> {
        if !Arc::ptr_eq(&stamp.owner, &self.identity) {
            return Err(FfiTimelineError::StaleSnapshot);
        }
        self.inner()?
            .newest_editable(stamp.version, stamp.generation)
            .map(|value| value.map(Into::into))
            .map_err(Into::into)
    }
}
