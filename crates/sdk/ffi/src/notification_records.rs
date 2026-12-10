//! Opaque account/generation provenance for inbox rows and targets; wire data never grants navigation.

use crate::{
    history_records::FfiChronologicalPoint, identity::FfiAccountId,
    message_fields::FfiExternalAuthor, notification_error::FfiNotificationError,
    notifications::FfiNotifications,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Bounded live-queue pressure without account IDs, message IDs, content or network addresses.
#[derive(Clone, Copy, uniffi::Record)]
pub struct FfiNotificationDiagnostics {
    /// Old unclaimed candidates evicted while waiting for permission/read evidence.
    pub deferred_evictions: u64,
    /// Old unclaimed candidates evicted while waiting for authoritative lookup.
    pub lookup_evictions: u64,
}

impl From<sdk::NotificationDiagnostics> for FfiNotificationDiagnostics {
    fn from(value: sdk::NotificationDiagnostics) -> Self {
        Self {
            deferred_evictions: value.deferred_evictions,
            lookup_evictions: value.lookup_evictions,
        }
    }
}

/// Exact backend notification tuple, distinct from a message-history cursor.
#[derive(Clone, uniffi::Record)]
pub struct FfiInboxCursor {
    /// Verbatim backend timestamp, retaining its precision.
    pub created_at: String,
    /// Backend notification row identity.
    pub id: String,
}

impl From<sdk::InboxCursor> for FfiInboxCursor {
    fn from(value: sdk::InboxCursor) -> Self {
        Self {
            created_at: value.created_at,
            id: value.id,
        }
    }
}

impl From<FfiInboxCursor> for sdk::InboxCursor {
    fn from(value: FfiInboxCursor) -> Self {
        Self {
            created_at: value.created_at,
            id: value.id,
        }
    }
}

/// Held SDK provenance. Call the owning notification service to validate before presentation or tap.
#[derive(uniffi::Object)]
pub struct FfiNotificationTarget {
    pub(crate) inner: sdk::NotificationTarget,
}

/// Persistable native navigation hints. They are not authorization or a replacement for validation.
#[derive(Clone, uniffi::Record)]
pub struct FfiNotificationLocation {
    /// Source account, including its canonical server identity.
    pub account: FfiAccountId,
    /// Diagnostic original connection epoch; cannot manufacture an admitted target.
    pub generation: u64,
    /// Original channel.
    pub channel_id: String,
    /// Original message, never an inbox-row ID.
    pub message_id: String,
}

#[uniffi::export]
impl FfiNotificationTarget {
    /// Returns location hints without advancing reading or changing the current account.
    #[must_use]
    pub fn location(&self) -> FfiNotificationLocation {
        FfiNotificationLocation {
            account: self.inner.account.into(),
            generation: self.inner.generation.get(),
            channel_id: self.inner.channel.to_string(),
            message_id: self.inner.message.to_string(),
        }
    }
}

/// Original authoritative inbox row, retaining exact account and generation ownership.
#[derive(uniffi::Object)]
pub struct FfiNotificationRecord {
    pub(crate) inner: sdk::NotificationRecord,
}

/// Cohesive inbox fields; absent backend values remain absent.
#[derive(Clone, uniffi::Record)]
pub struct FfiNotificationRecordView {
    /// Verified owner of the detached record.
    pub account: FfiAccountId,
    /// Generation of the authoritative fetch.
    pub generation: u64,
    /// Backend inbox row identifier.
    pub id: Option<String>,
    /// Original canonical message identifier.
    pub message_id: Option<String>,
    /// Original channel identifier.
    pub channel_id: Option<String>,
    /// Wire author; shared authorship rules must decide display identity.
    pub author_id: Option<String>,
    /// Original webhook identity.
    pub webhook_id: Option<String>,
    /// Original external identity, if supplied.
    pub external_author: Option<FfiExternalAuthor>,
    /// Backend inbox preview, distinct from a platform-delivery policy handoff.
    pub message_content: Option<String>,
    /// Backend read state, not inferred from selected-channel identity.
    pub read: Option<bool>,
    /// Exact backend timestamp string.
    pub created_at: Option<String>,
    /// SDK-classified direct mention, excluding general notifications and ordinary DMs.
    pub actual_mention: bool,
}

#[uniffi::export]
impl FfiNotificationRecord {
    /// Returns immutable fields without claiming history coverage or acknowledging a read.
    pub fn snapshot(&self) -> FfiNotificationRecordView {
        let record = self.inner.record.as_ref();
        FfiNotificationRecordView {
            account: self.inner.account.into(),
            generation: self.inner.generation.get(),
            id: record.id.clone(),
            message_id: record.message_id.clone(),
            channel_id: record.channel_id.clone(),
            author_id: record.author_id.clone(),
            webhook_id: record.webhook_id.clone(),
            external_author: record.external_author.as_ref().map(Into::into),
            message_content: record.message_content.clone(),
            read: record.read,
            created_at: record.created_at.clone(),
            actual_mention: self.inner.actual_mention,
        }
    }
}

/// Newest-first authoritative page and the exact next backend cursor.
#[derive(Clone, uniffi::Record)]
pub struct FfiInboxPage {
    /// Original account-scoped row handles.
    pub records: Vec<Arc<FfiNotificationRecord>>,
    /// Present only when the backend has another page.
    pub next: Option<FfiInboxCursor>,
}

impl From<sdk::InboxPage> for FfiInboxPage {
    fn from(value: sdk::InboxPage) -> Self {
        Self {
            records: value
                .records
                .into_iter()
                .map(|inner| Arc::new(FfiNotificationRecord { inner }))
                .collect(),
            next: value.next.map(Into::into),
        }
    }
}

/// One SDK FULL-ledger-claimed platform handoff, never a second Android claim protocol.
#[derive(uniffi::Object)]
pub struct FfiNotificationDelivery {
    pub(crate) inner: sdk::NotificationDelivery,
    source: Result<sdk::Session, FfiNotificationError>,
}

impl FfiNotificationDelivery {
    pub(crate) fn new(
        inner: sdk::NotificationDelivery,
        source: Result<sdk::Session, FfiNotificationError>,
    ) -> Arc<Self> {
        Arc::new(Self { inner, source })
    }
}

/// At-most-once delivery identity and policy outcomes. Text comes from the shared SDK UI projection.
#[derive(Clone, uniffi::Record)]
pub struct FfiNotificationDeliveryView {
    /// Validate with the original service immediately before presentation.
    pub target: Arc<FfiNotificationTarget>,
    /// Exact chronological message key, if the producer learned it.
    pub at: Option<FfiChronologicalPoint>,
    /// Direct conversation classification supplied by shared policy.
    pub direct: bool,
    /// Shared sound permission.
    pub sound: bool,
    /// Whether the shared policy supplied a content preview at all.
    pub has_preview: bool,
}

#[uniffi::export]
impl FfiNotificationDelivery {
    /// Acquires a separately owned service from the original source captured at boundary admission.
    /// No registry lookup occurs here or after this capability has been returned.
    ///
    /// # Errors
    /// Preserves failed source admission or shared validation after replacement, reconnect or revocation.
    pub fn source(&self) -> Result<Arc<FfiNotifications>, FfiNotificationError> {
        let session = self.source.as_ref().map_err(Clone::clone)?;
        session
            .notifications()
            .validate_target(&self.inner.target)?;
        Ok(FfiNotifications::from_session(session.clone()))
    }

    /// Reads already-claimed handoff metadata; does not create a new durable claim.
    pub fn snapshot(&self) -> FfiNotificationDeliveryView {
        FfiNotificationDeliveryView {
            target: Arc::new(FfiNotificationTarget {
                inner: self.inner.target.clone(),
            }),
            at: self.inner.at.map(Into::into),
            direct: self.inner.direct,
            sound: self.inner.sound,
            has_preview: self.inner.preview.is_some(),
        }
    }
}
