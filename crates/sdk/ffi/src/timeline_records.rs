//! Foreign timeline rows, preserving exact SDK payloads and window publication evidence.

use std::sync::Arc;

use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;

use crate::{
    content::FfiContent,
    history_records::{FfiHistoryClosedReason, FfiHistoryCursor},
    message::FfiMessage,
    outgoing_records::FfiOperation,
};

/// Direction of a page or gap.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiTimelineDirection {
    /// Earlier chronological messages.
    Older,
    /// Later chronological messages.
    Newer,
}

impl From<FfiTimelineDirection> for ui::TimelineDirection {
    fn from(value: FfiTimelineDirection) -> Self {
        match value {
            FfiTimelineDirection::Older => Self::Older,
            FfiTimelineDirection::Newer => Self::Newer,
        }
    }
}

/// An explicit SDK coverage gap, with the exact server cursor used to fill it.
#[derive(Clone, uniffi::Record)]
pub struct FfiHistoryGap {
    /// Exact excluded page boundary.
    pub cursor: FfiHistoryCursor,
    /// Direction from that boundary.
    pub direction: FfiTimelineDirection,
}

impl From<&sdk::HistoryGap> for FfiHistoryGap {
    fn from(value: &sdk::HistoryGap) -> Self {
        Self {
            cursor: (&value.cursor).into(),
            direction: if value.order == sdk::HistoryOrder::Asc {
                FfiTimelineDirection::Newer
            } else {
                FfiTimelineDirection::Older
            },
        }
    }
}

/// The source of a reply. Unknown never becomes Deleted without a tombstone.
#[derive(Clone, uniffi::Enum)]
pub enum FfiReplyOriginal {
    /// Canonical held payload and parsed content, possibly outside the visible window.
    Held {
        /// Canonical backend message UUID.
        id: String,
        /// Original immutable SDK message revision.
        message: Arc<FfiMessage>,
        /// Shared parsed revision for that same message.
        content: Arc<FfiContent>,
    },
    /// A local outgoing create that has not entered canonical history.
    Local {
        /// Earlier local outgoing create UUID.
        operation_id: String,
    },
    /// Known deleted in this cache incarnation.
    Deleted,
    /// Uncached, evicted or otherwise unproven.
    Unknown,
}

impl From<ui::ReplyOriginal> for FfiReplyOriginal {
    fn from(value: ui::ReplyOriginal) -> Self {
        match value {
            ui::ReplyOriginal::Held {
                id,
                message,
                content,
            } => Self::Held {
                id: id.to_string(),
                message: FfiMessage::from_arc(message),
                content: FfiContent::from_arc(content),
            },
            ui::ReplyOriginal::Local { local } => Self::Local {
                operation_id: local.to_string(),
            },
            ui::ReplyOriginal::Deleted => Self::Deleted,
            _ => Self::Unknown,
        }
    }
}

/// Independently addressable rows; Kotlin must not combine grouped authors into a single data row.
#[derive(Clone, uniffi::Enum)]
pub enum FfiTimelineItem {
    /// Stable local create, including typed Failed, Unknown and confirmed-but-unprojected Sent.
    LocalEcho {
        /// Stable caller-chosen local operation UUID.
        id: String,
        /// Committed intent with metadata-only attachment observations.
        operation: FfiOperation,
        /// SDK-owned reply resolution, when this local create is a reply.
        reply: Option<FfiReplyOriginal>,
    },
    /// Canonical chronological message with shared parsed content and unsettled local changes.
    Message {
        /// Canonical backend message UUID.
        id: String,
        /// Original immutable SDK message revision.
        message: Arc<FfiMessage>,
        /// Shared parsed revision corresponding to this message publication.
        content: Arc<FfiContent>,
        /// SDK-owned resolution of the original replied-to message.
        reply: Option<FfiReplyOriginal>,
        /// Unsettled local change without inferred server acknowledgment.
        pending: Option<FfiOperation>,
    },
    /// Local civil day, in signed days since the Unix epoch.
    Date {
        /// Local civil day as signed days since the Unix epoch.
        day: i64,
        /// Message UUID immediately after this separator.
        before_message_id: String,
    },
    /// First known unread message; draw as an overlay if the native design requires it.
    Unread {
        /// First message UUID the SDK currently proves unread.
        before_message_id: String,
    },
    /// Unknown chronological coverage.
    Gap {
        /// Exact excluded boundary and direction of unknown coverage.
        gap: FfiHistoryGap,
    },
    /// An active page operation.
    Loading {
        /// Direction currently being paged by the SDK window.
        direction: FfiTimelineDirection,
    },
    /// A future row kind; it carries no invented authority.
    Unsupported,
}

impl From<&ui::TimelineItem> for FfiTimelineItem {
    fn from(value: &ui::TimelineItem) -> Self {
        match value {
            ui::TimelineItem::LocalEcho {
                id,
                operation,
                reply,
            } => Self::LocalEcho {
                id: id.to_string(),
                operation: operation.as_ref().into(),
                reply: reply.clone().map(Into::into),
            },
            ui::TimelineItem::Message {
                id,
                message,
                content,
                reply,
                pending,
            } => Self::Message {
                id: id.to_string(),
                message: FfiMessage::from_arc(Arc::clone(message)),
                content: FfiContent::from_arc(Arc::clone(content)),
                reply: reply.clone().map(Into::into),
                pending: pending.as_deref().map(Into::into),
            },
            ui::TimelineItem::DateSeparator { day, before } => Self::Date {
                day: *day,
                before_message_id: before.to_string(),
            },
            ui::TimelineItem::UnreadMarker { before } => Self::Unread {
                before_message_id: before.to_string(),
            },
            ui::TimelineItem::Gap(gap) => Self::Gap { gap: gap.into() },
            ui::TimelineItem::Loading(direction) => Self::Loading {
                direction: match direction {
                    ui::TimelineDirection::Older => FfiTimelineDirection::Older,
                    ui::TimelineDirection::Newer => FfiTimelineDirection::Newer,
                },
            },
            _ => Self::Unsupported,
        }
    }
}

/// Opaque publication evidence. It cannot be fabricated from a diagnostic generation number.
#[derive(uniffi::Object)]
pub struct FfiTimelineStamp {
    pub(crate) owner: Arc<()>,
    pub(crate) version: u64,
    pub(crate) generation: sdk::Generation,
}

#[uniffi::export]
impl FfiTimelineStamp {
    /// Window publication sequence, for native memoization and diagnostics.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }
    /// Connection epoch, diagnostic only; the original typed stamp is required for reading.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation.get()
    }
}

crate::list_diff::define_list_diff!(FfiTimelineDiff, FfiTimelineItem);

/// Atomic initial timeline image.
#[derive(Clone, uniffi::Record)]
pub struct FfiTimelineSnapshot {
    /// Evidence belonging to exactly these rows and this window.
    pub stamp: Arc<FfiTimelineStamp>,
    /// Rows in ascending chronological order.
    pub items: Vec<FfiTimelineItem>,
}

/// Ordered list transition or terminal closure.
#[derive(Clone, uniffi::Enum)]
pub enum FfiTimelineEvent {
    /// Apply the complete batch before adopting its stamp.
    Update {
        /// Exact window evidence to adopt after applying every diff in this batch.
        stamp: Arc<FfiTimelineStamp>,
        /// Sequential shared vector edits; reset replaces the complete prior image.
        diffs: Vec<FfiTimelineDiff>,
    },
    /// Terminal account/channel revocation.
    Closed {
        /// Exact account or channel revocation that ended this window.
        reason: FfiHistoryClosedReason,
    },
}

/// A page operation's metadata; payloads arrive through the existing timeline observation.
#[derive(Clone, uniffi::Record)]
pub struct FfiTimelinePage {
    /// Epoch that admitted the page.
    pub generation: u64,
    /// Returned message count, including overlap.
    pub message_count: u64,
    /// More history may exist in this direction.
    pub has_more: bool,
}

impl From<ui::TimelinePage> for FfiTimelinePage {
    fn from(value: ui::TimelinePage) -> Self {
        Self {
            generation: value.generation.get(),
            message_count: value.message_count as u64,
            has_more: value.has_more,
        }
    }
}
