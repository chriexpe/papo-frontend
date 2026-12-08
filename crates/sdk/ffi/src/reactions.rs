//! Desired reaction membership enters the SDK's bounded coalescer and existing durable outbox.

use crate::{
    error::FfiError, identity::parse_uuid, outgoing_errors::FfiOutgoingError,
    outgoing_payload::FfiMessageTarget, reaction_records::FfiReactionEmoji, session::FfiSession,
};
use papo_sdk_ui::sdk::operations::reactions as sdk;
use std::sync::Arc;

/// Desired own reaction membership submitted to the shared account coalescer.
#[derive(Clone, uniffi::Record)]
pub struct FfiReactionIntent {
    /// Backend channel UUID containing the target message.
    pub channel_id: String,
    /// Exact confirmed message or unresolved local-message dependency.
    pub message: FfiMessageTarget,
    /// Concrete custom emoji or Unicode glyph identity.
    pub emoji: FfiReactionEmoji,
    /// Desired membership: true adds this account's reaction, false removes it.
    pub add: bool,
    /// Caller-created UUID for this admission attempt.
    pub local_id: String,
    /// Exact native timestamp in microseconds since the Unix epoch.
    pub at_us: i64,
}
/// Admission result; neither variant proves server delivery.
#[derive(Clone, uniffi::Enum)]
pub enum FfiReactionAdmission {
    /// A new durable outgoing intent was admitted.
    Queued {
        /// Local UUID of the admitted operation.
        local_id: String,
    },
    /// The desired membership was folded into an existing admitted intent.
    CoalescedInto {
        /// Original local UUID retained by the shared coalescer.
        local_id: String,
    },
    /// A future shared admission result unknown to this binding.
    Unsupported,
}
/// Typed rejection from reaction validation, bounded admission or account lifetime.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiReactionError {
    /// Shared validation rejected the desired membership or target.
    #[error("invalid reaction input")]
    InvalidInput,
    /// The shared bounded reaction service has no available admission capacity.
    #[error("reaction capacity exceeded")]
    Busy,
    /// The captured account incarnation was closed.
    #[error("reaction account closed")]
    Closed,
    /// A newer account generation superseded this intent.
    #[error("reaction generation superseded")]
    Superseded,
    /// The existing durable outbox could not admit the intent.
    #[error("reaction admission failed")]
    Outgoing {
        /// Exact typed outgoing admission or persistence failure.
        reason: FfiOutgoingError,
    },
    /// Input decoding failed before shared reaction admission.
    #[error("reaction boundary failed")]
    Boundary {
        /// Sanitized malformed-identity or target failure.
        reason: FfiError,
    },
    /// A future shared failure category unknown to this binding.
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
/// Exact account's shared desired-membership service and bounded coalescer.
#[derive(uniffi::Object)]
pub struct FfiReactions {
    inner: sdk::ReactionService,
}
#[uniffi::export]
impl FfiSession {
    /// Captures this account's existing reaction service without starting another queue.
    #[must_use]
    pub fn reactions(&self) -> Arc<FfiReactions> {
        Arc::new(FfiReactions {
            inner: self.inner.reactions(),
        })
    }
}
#[uniffi::export]
impl FfiReactions {
    /// Returns admission, never delivery; cancellation is not evidence of rollback.
    ///
    /// # Errors
    /// Returns typed malformed-input, capacity, closed/superseded-account or durable
    /// outgoing-admission failures. A cancelled await does not prove no intent was admitted.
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
