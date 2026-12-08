//! Attachment presentation facts without staging ownership; explicit actions acquire SDK capabilities.

use papo_sdk_ui::sdk;

/// Source state at the time an operation was observed, without ownership of that source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAttachmentAvailability {
    /// The observed operation held a staged file; it may later be released by the SDK.
    Staged,
    /// The observed operation held an unfinished copy or preparation.
    Pending,
    /// The operation retained only metadata after releasing its source.
    Released,
    /// The source representation is not supported by this binding.
    Unsupported,
}

/// Immutable attachment facts for timeline and outbox rows. Retaining or cloning this record
/// never pins a staged file, keeps a pending preparation alive or grants access to file bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiObservedAttachment {
    /// Source state in this publication; explicit capture rechecks the current operation.
    pub availability: FfiAttachmentAvailability,
    /// Exact staged byte length when known, including a genuine zero-length file.
    /// Pending, released and unsupported sources have no known byte length here.
    pub size_bytes: Option<u64>,
}

impl From<&sdk::OutgoingAttachment> for FfiObservedAttachment {
    fn from(value: &sdk::OutgoingAttachment) -> Self {
        let (availability, size_bytes) = match value.content() {
            sdk::OutgoingAttachmentContent::Staged(file) => (
                FfiAttachmentAvailability::Staged,
                Some(file.size_bytes()),
            ),
            sdk::OutgoingAttachmentContent::Pending(_) => {
                (FfiAttachmentAvailability::Pending, None)
            }
            sdk::OutgoingAttachmentContent::Released => {
                (FfiAttachmentAvailability::Released, None)
            }
            _ => (FfiAttachmentAvailability::Unsupported, None),
        };
        Self {
            availability,
            size_bytes,
        }
    }
}
