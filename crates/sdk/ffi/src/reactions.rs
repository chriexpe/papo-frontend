//! Desired reaction membership enters the SDK's bounded coalescer and existing durable outbox.

use crate::{
    error::FfiError, identity::parse_uuid, outgoing_errors::FfiOutgoingError,
    outgoing_payload::FfiMessageTarget, reaction_records::FfiReactionEmoji, session::FfiSession,
};
use papo_sdk_ui::sdk::operations::reactions as sdk;
use std::sync::Arc;

#[derive(Clone, uniffi::Record)]
pub struct FfiReactionIntent {
    pub channel_id: String,
    pub message: FfiMessageTarget,
    pub emoji: FfiReactionEmoji,
    pub add: bool,
    pub local_id: String,
    pub at_us: i64,
}
#[derive(Clone, uniffi::Enum)]
pub enum FfiReactionAdmission {
    Queued { local_id: String },
    CoalescedInto { local_id: String },
    Unsupported,
}
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiReactionError {
    #[error("invalid reaction input")]
    InvalidInput,
    #[error("reaction capacity exceeded")]
    Busy,
    #[error("reaction account closed")]
    Closed,
    #[error("reaction generation superseded")]
    Superseded,
    #[error("reaction admission failed")]
    Outgoing { reason: FfiOutgoingError },
    #[error("reaction boundary failed")]
    Boundary { reason: FfiError },
    #[error("unsupported reaction failure")]
    Unsupported,
}
impl From<FfiError> for FfiReactionError {
    fn from(reason: FfiError) -> Self {
        Self::Boundary { reason }
    }
}
impl From<sdk::ReactionError> for FfiReactionError {
    fn from(value: sdk::ReactionError) -> Self {
        match value {
            sdk::ReactionError::InvalidInput => Self::InvalidInput,
            sdk::ReactionError::Busy => Self::Busy,
            sdk::ReactionError::Closed => Self::Closed,
            sdk::ReactionError::Superseded => Self::Superseded,
            sdk::ReactionError::Outgoing(reason) => Self::Outgoing {
                reason: reason.as_ref().into(),
            },
            _ => Self::Unsupported,
        }
    }
}
#[derive(uniffi::Object)]
pub struct FfiReactions {
    inner: sdk::ReactionService,
}
#[uniffi::export]
impl FfiSession {
    pub fn reactions(&self) -> Arc<FfiReactions> {
        Arc::new(FfiReactions {
            inner: self.inner.reactions(),
        })
    }
}
#[uniffi::export]
impl FfiReactions {
    /// Returns admission, never delivery; cancellation is not evidence of rollback.
    pub async fn set(
        &self,
        intent: FfiReactionIntent,
    ) -> Result<FfiReactionAdmission, FfiReactionError> {
        let intent = sdk::ReactionIntent {
            channel: parse_uuid(&intent.channel_id)?,
            message: intent.message.try_into()?,
            emoji: intent.emoji.try_into()?,
            add: intent.add,
            local: parse_uuid(&intent.local_id)?,
            at: papo_sdk_ui::sdk::UnixMicros(intent.at_us),
        };
        Ok(match self.inner.set(intent).await? {
            sdk::ReactionAdmission::Queued(id) => FfiReactionAdmission::Queued {
                local_id: id.to_string(),
            },
            sdk::ReactionAdmission::CoalescedInto(id) => FfiReactionAdmission::CoalescedInto {
                local_id: id.to_string(),
            },
            _ => FfiReactionAdmission::Unsupported,
        })
    }
}
