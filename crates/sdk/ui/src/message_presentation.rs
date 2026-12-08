//! Cohesive message affordances over the exact committed outgoing image.
use crate::{ChannelCapabilities, MessageActions, ReactionChip};
use papo_sdk::{Message, Operation, OutgoingSnapshot, Uuid};
use std::sync::Arc;

/// Derived row/menu facts; metadata and mutation authority remain with the source SDK services.
pub struct MessagePresentation {
    /// Actions from authorship, capabilities and unsettled deletion state.
    pub actions: MessageActions,
    /// Confirmed counts, own membership and queued reaction state.
    pub reactions: Vec<ReactionChip>,
    /// The same unsettled edit/delete a timeline row carries.
    pub pending: Option<Arc<Operation>>,
}

/// Computes one message's facts without a foreign client rebuilding pending-operation policy.
#[must_use]
pub fn message_presentation(
    message: &Message,
    outgoing: &OutgoingSnapshot,
    pinned: Option<bool>,
    account_user: Uuid,
    capabilities: Option<ChannelCapabilities>,
) -> MessagePresentation {
    let pending = message
        .channel_id
        .as_deref()
        .and_then(|id| id.parse().ok())
        .zip(message.id.as_deref().and_then(|id| id.parse().ok()))
        .and_then(|(channel, id)| {
            crate::timeline_window::pending_changes::by_message(outgoing, channel).remove(&id)
        });
    MessagePresentation {
        actions: crate::message_actions(
            message,
            pending.as_deref(),
            pinned,
            account_user,
            capabilities,
        ),
        reactions: crate::reaction_chips(message, outgoing),
        pending,
    }
}
