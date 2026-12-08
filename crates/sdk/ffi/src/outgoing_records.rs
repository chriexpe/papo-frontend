//! Committed outgoing snapshots and honest progress; no send state is inferred at the boundary.

use std::sync::Arc;

use papo_sdk_ui::sdk;

use crate::{identity::FfiAccountId, message::FfiMessage, outgoing_payload::FfiOperationKind};

/// The SDK's durable operation state; admission and backend delivery are separate facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiOperationState {
    /// Committed intent awaiting staged or prepared attachment bytes.
    Preparing,
    /// Committed intent eligible for its next permitted dispatch.
    Queued,
    /// Dispatch claim committed before network execution.
    Sending,
    /// Authoritative backend acknowledgment durably recorded.
    Sent,
    /// Definite refusal, cancellation or lost attachment.
    Failed,
    /// The backend may have accepted the operation; automatic retry is forbidden.
    Unknown,
    /// A newer SDK state the current binding cannot interpret.
    Unsupported,
}

impl From<sdk::OperationState> for FfiOperationState {
    fn from(value: sdk::OperationState) -> Self {
        match value {
            sdk::OperationState::Preparing => Self::Preparing,
            sdk::OperationState::Queued => Self::Queued,
            sdk::OperationState::Sending => Self::Sending,
            sdk::OperationState::Sent => Self::Sent,
            sdk::OperationState::Failed => Self::Failed,
            sdk::OperationState::Unknown => Self::Unknown,
            _ => Self::Unsupported,
        }
    }
}

/// A definite durable operation failure, distinct from an uncertain network outcome.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiOperationFailure {
    /// The backend rejected the complete request.
    Rejected {
        /// HTTP rejection status.
        status: u16,
    },
    /// An earlier local target was discarded or definitely failed.
    Dependency,
    /// The user canceled before complete request bytes could reach the transport.
    Cancelled,
    /// Staging did not survive or complete; this operation is discard-only.
    AttachmentLost,
    /// Staging, size, quota or transformation policy refused an attachment.
    AttachmentRefused,
    /// A newer SDK failure the current binding cannot interpret.
    Unsupported,
}

impl From<sdk::OperationFailure> for FfiOperationFailure {
    fn from(value: sdk::OperationFailure) -> Self {
        match value {
            sdk::OperationFailure::Rejected(status) => Self::Rejected { status },
            sdk::OperationFailure::Dependency => Self::Dependency,
            sdk::OperationFailure::Cancelled => Self::Cancelled,
            sdk::OperationFailure::AttachmentLost => Self::AttachmentLost,
            sdk::OperationFailure::AttachmentRefused => Self::AttachmentRefused,
            _ => Self::Unsupported,
        }
    }
}

/// One committed intent or retained authoritative receipt from its account's outbox.
#[derive(Clone, uniffi::Record)]
pub struct FfiOperation {
    /// Caller-chosen local UUID; never a backend idempotency key.
    pub id: String,
    /// Original channel UUID.
    pub channel_id: String,
    /// Typed immutable submitted payload; attachment observations contain no source ownership.
    /// Use the owning outgoing service's explicit capture action to acquire a current source.
    pub kind: FfiOperationKind,
    /// Current durable dispatch state.
    pub state: FfiOperationState,
    /// Number of SDK dispatch attempts.
    pub attempts: u32,
    /// Earlier same-channel local operation on which this intent depends.
    pub depends_on: Option<String>,
    /// Definite failure details, when the SDK recorded them.
    pub failure: Option<FfiOperationFailure>,
    /// Authoritative backend message UUID, when acknowledged.
    pub message_id: Option<String>,
    /// Whether canonical history has incorporated or superseded the receipt.
    pub history_projected: bool,
    /// Authoritative response retained while canonical projection catches up.
    pub message: Option<Arc<FfiMessage>>,
    /// Local admission timestamp in Unix microseconds.
    pub created_at_us: i64,
}

impl From<&sdk::Operation> for FfiOperation {
    fn from(value: &sdk::Operation) -> Self {
        Self {
            id: value.id.to_string(),
            channel_id: value.channel_id.to_string(),
            kind: value.kind.as_ref().into(),
            state: value.state.into(),
            attempts: value.attempts,
            depends_on: value.depends_on.map(|id| id.to_string()),
            failure: value.failure.map(Into::into),
            message_id: value.message_id.map(|id| id.to_string()),
            history_projected: value.history_projected,
            message: value
                .message
                .as_ref()
                .map(|message| FfiMessage::from_arc(Arc::clone(message))),
            created_at_us: value.created_at_us,
        }
    }
}

/// Ephemeral transport progress, never evidence that the backend committed a message.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiUploadProgress {
    /// Exact account that owns the in-flight request.
    pub account: FfiAccountId,
    /// Original local operation UUID.
    pub operation_id: String,
    /// Attachment bytes consumed by the transport so far.
    pub bytes_uploaded: u64,
    /// Total attachment bytes in this request.
    pub total_bytes: u64,
    /// Per-attachment progress in the original message's attachment order.
    pub attachments: Vec<FfiAttachmentProgress>,
}

/// One attachment's share of the SDK's consumed-byte progress.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiAttachmentProgress {
    /// Bytes consumed for this attachment.
    pub bytes_uploaded: u64,
    /// Bytes to consume for this attachment.
    pub total_bytes: u64,
}

/// An observable dispatcher problem independent of retained durable intent.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiOutgoingFault {
    /// Durable queue or attachment storage could not be read or updated.
    Storage,
    /// Dispatch cannot currently proceed.
    Unavailable,
    /// A newer SDK fault the current binding cannot interpret.
    Unsupported,
}

impl From<sdk::OutgoingFault> for FfiOutgoingFault {
    fn from(value: sdk::OutgoingFault) -> Self {
        match value {
            sdk::OutgoingFault::Storage => Self::Storage,
            sdk::OutgoingFault::Unavailable => Self::Unavailable,
            _ => Self::Unsupported,
        }
    }
}

/// Projects only progress from its coherent source snapshot, without translating operation payloads.
pub(crate) fn upload_progress(value: &sdk::OutgoingSnapshot) -> Option<FfiUploadProgress> {
    value.upload_progress.map(|progress| {
        let attachments = value
            .operations
            .iter()
            .find(|operation| operation.id == progress.operation_id)
            .and_then(|operation| match operation.kind.as_ref() {
                sdk::OperationKind::Message(message) => Some(progress.per_attachment(message)),
                _ => None,
            })
            .unwrap_or_default()
            .into_iter()
            .map(|value| FfiAttachmentProgress {
                bytes_uploaded: value.bytes_uploaded,
                total_bytes: value.total_bytes,
            })
            .collect();
        FfiUploadProgress {
            account: progress.account.into(),
            operation_id: progress.operation_id.to_string(),
            bytes_uploaded: progress.bytes_uploaded,
            total_bytes: progress.total_bytes,
            attachments,
        }
    })
}

/// One coherent full image; list UIs normally consume the incremental outgoing observer.
#[derive(Clone, uniffi::Record)]
pub struct FfiOutgoingSnapshot {
    /// Exact source account; absent only in the SDK's cleared image.
    pub account: Option<FfiAccountId>,
    /// SDK publication sequence.
    pub version: u64,
    /// Committed operations in SDK order.
    pub operations: Vec<FfiOperation>,
    /// Ephemeral upload overlay from this same publication.
    pub upload_progress: Option<FfiUploadProgress>,
    /// Independent dispatch fault from this same publication.
    pub fault: Option<FfiOutgoingFault>,
}

impl From<&sdk::OutgoingSnapshot> for FfiOutgoingSnapshot {
    fn from(value: &sdk::OutgoingSnapshot) -> Self {
        Self {
            account: value.account.map(Into::into),
            version: value.version,
            operations: value
                .operations
                .iter()
                .map(|operation| operation.as_ref().into())
                .collect(),
            upload_progress: upload_progress(value),
            fault: value.fault.map(Into::into),
        }
    }
}
