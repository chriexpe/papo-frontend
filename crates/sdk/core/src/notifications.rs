//! Shared notification policy and FULL claims across live, push and background; platforms own banner presentation.

pub(crate) mod backend;
pub(crate) mod context;
pub(crate) mod deliver;
pub(crate) mod inbox;
pub(crate) mod ledger;
pub(crate) mod live;
mod live_queue;
pub(crate) mod policy;
pub(crate) mod push;
mod triggers;
pub use inbox::{InboxCursor, InboxPage, NotificationRecord};
pub use policy::{ChannelNotificationMode, NotificationSettings};
pub use push::{PushDevice, PushRegistration};
#[cfg(all(test, target_os = "linux"))]
mod crash;
#[cfg(test)]
mod delivery_race_tests;
#[cfg(test)]
mod policy_signal_tests;
#[cfg(test)]
mod read_evidence_tests;
#[cfg(test)]
mod retention_tests;
#[cfg(test)]
mod sender_tests;
#[cfg(test)]
pub(crate) mod tests;

use crate::{AccountId, ClientError, Generation, Session, Uuid};
use std::{
    collections::BTreeSet,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64},
    },
};
use tokio::sync::{mpsc, watch};

/// Independent notification failures; canonical history remains readable.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NotificationError {
    /// Corrupt or incomplete backend/storage record.
    #[error("invalid notification data")]
    InvalidData,
    /// Notification producer or platform consumer exceeded its bounded queue.
    #[error("notification queue overflow")]
    Overflow,
    /// Authentication, generation, storage or transport failure.
    #[error(transparent)]
    Session(#[from] ClientError),
}
impl From<crate::InvalidMessageKey> for NotificationError {
    fn from(_: crate::InvalidMessageKey) -> Self {
        Self::InvalidData
    }
}
impl From<crate::StorageError> for NotificationError {
    fn from(error: crate::StorageError) -> Self {
        Self::Session(error.into())
    }
}
impl From<crate::storage_worker::WorkerError> for NotificationError {
    fn from(error: crate::storage_worker::WorkerError) -> Self {
        Self::from(crate::StorageError::from(error))
    }
}
impl From<rusqlite::Error> for NotificationError {
    fn from(error: rusqlite::Error) -> Self {
        Self::from(crate::StorageError::from(error))
    }
}

/// Observable state independent of the resource/history services.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotificationStatus {
    /// Account was revoked; no later work can deliver from it.
    Closed,
    /// No producer failure has been observed.
    Ready,
    /// A producer failed; refreshing inbox remains independently available.
    Fault,
}

/// Account-scoped live notification queue diagnostics, free of IDs or message content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct NotificationDiagnostics {
    /// Oldest unclaimed deferred-evidence candidates dropped when the bounded queue filled.
    pub deferred_evictions: u64,
    /// Oldest unclaimed deferred-lookup candidates dropped when the bounded queue filled.
    pub lookup_evictions: u64,
}

/// Account-scoped identity validated again immediately before client navigation/presentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationTarget {
    /// Verified source account.
    pub account: AccountId,
    /// Connection that admitted the candidate.
    pub generation: Generation,
    /// Original channel identity.
    pub channel: Uuid,
    /// Canonical backend message, never a notification row ID.
    pub message: Uuid,
}

/// Claimed at-most-once platform handoff. Clients translate generic/private presentation;
/// `papo_sdk_ui::notification_text` names its sender and place and sums its preview up.
#[derive(Clone)]
pub struct NotificationDelivery {
    /// Scoped identity; call `validate_target` before presentation/tap navigation.
    pub target: NotificationTarget,
    /// Who sent the message. Always given: a notification names its sender even when the
    /// preview policy keeps the content out.
    pub sender: NotificationSender,
    /// The message's place in history (its time and ID), for opening it at that place on a
    /// tap (`MessageKey::to_cursor`); None when the producer never learned it.
    pub at: Option<crate::MessageKey>,
    /// The message is in a direct conversation, not a server channel.
    pub direct: bool,
    /// The message's content, absent unless account and device policy explicitly allow it.
    pub preview: Option<NotificationPreview>,
    /// Whether sound is permitted by the shared policy.
    pub sound: bool,
}

/// Who sent a notified message, as the message states it; never its content.
#[derive(Clone, Default)]
pub struct NotificationSender {
    /// The backend person who wrote the message, absent for a webhook or bridged identity.
    pub author: Option<Uuid>,
    /// The webhook that posted the message.
    pub webhook: Option<Uuid>,
    /// The bridged or webhook identity the message speaks as, which wins over `author`.
    pub external: Option<papo_api::wire::ExternalAuthor>,
}

/// The account's own notification switches (`notifications.*`) as the server confirmed them.
/// A switch the server leaves unstated counts as on, as the delivery policy reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the backend's four independent switches"
)]
pub struct AccountNotifications {
    /// Notify at all (`notifications.enabled`).
    pub enabled: bool,
    /// Notify mentions and replies (`notifications.mentions`).
    pub mentions: bool,
    /// Show the message in the notification (`notifications.messagePreview`).
    pub message_preview: bool,
    /// Play the notification sound (`notifications.sound`).
    pub sound: bool,
}

/// A notified message's content, carried only where the preview policy allows it.
#[derive(Clone, Default)]
pub struct NotificationPreview {
    /// The message's source text, at most 512 characters; may be empty (media only).
    pub content: String,
    /// The message's attachments when the live gateway delivered it; empty from inbox rows,
    /// which carry text only.
    pub attachments: Vec<papo_api::wire::Attachment>,
}

pub(crate) struct Notifications {
    pub push_closing: AtomicBool,
    pub inbox_revision: AtomicU64,
    pub backend: Mutex<Option<backend::BackendPolicy>>,
    pub canonical_points: tokio::sync::Mutex<context::CanonicalPoints>,
    pub poll_serial: tokio::sync::Mutex<()>,
    pub serial: tokio::sync::Mutex<()>,
    pub context: Mutex<BTreeSet<Uuid>>,
    pub deliveries: mpsc::Sender<NotificationDelivery>,
    pub receiver: tokio::sync::Mutex<mpsc::Receiver<NotificationDelivery>>,
    pub events: Mutex<Option<mpsc::Sender<crate::Generated<papo_api::gateway::Event>>>>,
    pub status: watch::Sender<NotificationStatus>,
    pub policy_changes: watch::Sender<()>,
    /// The confirmed account switches, from each `whoami` of the current connection.
    pub account: watch::Sender<Option<AccountNotifications>>,
    pub deferred_evictions: AtomicU64,
    pub lookup_evictions: AtomicU64,
}
impl Default for Notifications {
    fn default() -> Self {
        let (deliveries, receiver) = mpsc::channel(64);
        Self {
            push_closing: AtomicBool::new(false),
            inbox_revision: AtomicU64::new(0),
            backend: Mutex::default(),
            canonical_points: tokio::sync::Mutex::default(),
            poll_serial: tokio::sync::Mutex::new(()),
            serial: tokio::sync::Mutex::new(()),
            context: Mutex::default(),
            deliveries,
            receiver: tokio::sync::Mutex::new(receiver),
            events: Mutex::default(),
            status: watch::channel(NotificationStatus::Ready).0,
            policy_changes: watch::channel(()).0,
            account: watch::channel(None).0,
            deferred_evictions: AtomicU64::new(0),
            lookup_evictions: AtomicU64::new(0),
        }
    }
}

/// One account policy/inbox/claim capability. Clones share a single consuming delivery queue.
#[derive(Clone)]
pub struct NotificationService {
    pub(crate) session: Session,
}
impl Session {
    /// Gets shared notification policy and authoritative inbox operations.
    #[must_use]
    pub fn notifications(&self) -> NotificationService {
        NotificationService {
            session: self.clone(),
        }
    }
}
impl NotificationService {
    /// Subscribes to independent producer faults; no message content enters status diagnostics.
    #[must_use]
    pub fn subscribe_status(&self) -> watch::Receiver<NotificationStatus> {
        self.session.inner.notifications.status.subscribe()
    }
    /// Returns account-scoped live notification queue diagnostics without IDs or message content.
    #[must_use]
    pub fn diagnostics(&self) -> NotificationDiagnostics {
        let notifications = &self.session.inner.notifications;
        NotificationDiagnostics {
            deferred_evictions: notifications
                .deferred_evictions
                .load(std::sync::atomic::Ordering::Relaxed),
            lookup_evictions: notifications
                .lookup_evictions
                .load(std::sync::atomic::Ordering::Relaxed),
        }
    }
    /// The account's notification switches as the server last confirmed them; None until
    /// this account's connection has read them. Change one with
    /// `Operations::change_notification_switch`. A change made on another device shows at the
    /// next connection: the backend announces none.
    #[must_use]
    pub fn account_notifications(&self) -> Option<AccountNotifications> {
        *self.session.inner.notifications.account.borrow()
    }
    /// Follows [`Self::account_notifications`].
    #[must_use]
    pub fn subscribe_account_notifications(&self) -> watch::Receiver<Option<AccountNotifications>> {
        self.session.inner.notifications.account.subscribe()
    }
    /// Supplies currently visible channels, without navigation/widget state. Empty means no suppression.
    /// # Errors
    /// Rejects revoked account handles.
    pub fn set_visible_channels(&self, channels: BTreeSet<Uuid>) -> Result<(), NotificationError> {
        self.session
            .inner
            .epochs
            .apply(self.session.generation(), || {
                *self
                    .session
                    .inner
                    .notifications
                    .context
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = channels;
            })?;
        Ok(())
    }
    /// Consumes one already committed delivery. Multiple consumers compete, never broadcast duplicates.
    /// # Errors
    /// Returns revoked account; stale queued generations are silently discarded.
    pub async fn next_delivery(&self) -> Result<NotificationDelivery, NotificationError> {
        let session = &self.session;
        let mut receiver = session.inner.notifications.receiver.lock().await;
        loop {
            let delivery = tokio::select! { biased;
                () = session.inner.root.cancelled() => return Err(ClientError::Closed.into()),
                value = receiver.recv() => value.ok_or(ClientError::Closed)?,
            };
            if session
                .inner
                .epochs
                .validate(delivery.target.generation)
                .is_ok()
            {
                return Ok(delivery);
            }
        }
    }

    /// Validates account and generation before a notification handoff or tap; never marks read.
    /// # Errors
    /// Returns foreign identity, missing channel or stale/revoked session.
    pub fn validate_target(&self, target: &NotificationTarget) -> Result<(), NotificationError> {
        if target.account != self.session.account() {
            return Err(NotificationError::InvalidData);
        }
        self.session.inner.epochs.validate(target.generation)?;
        if crate::reading::evidence::channel_gate_sync(
            &self.session.inner,
            target.channel,
            target.generation,
        ) != crate::reading::evidence::ChannelGate::Proceed
        {
            return Err(NotificationError::InvalidData);
        }
        let resources =
            policy::PolicyResources::from_snapshot(&self.session.inner.resources.borrow());
        if resources.generation() != target.generation
            || !policy::contains_channel(&resources, target.channel)
        {
            return Err(NotificationError::InvalidData);
        }
        Ok(())
    }
    /// `target`, tapped now, at this account's current connection: the account must be this
    /// one and the channel one it still reads on the connection it has now. A delivery's
    /// target names the connection that admitted it, which a reconnect since then replaced,
    /// so [`Self::validate_target`] alone would refuse every later tap. Never marks read.
    /// # Errors
    /// Returns foreign identity, missing channel or stale/revoked session.
    pub fn current_target(
        &self,
        target: &NotificationTarget,
    ) -> Result<NotificationTarget, NotificationError> {
        if target.account != self.session.account() {
            return Err(NotificationError::InvalidData);
        }
        let current = NotificationTarget {
            generation: self.session.generation(),
            ..target.clone()
        };
        self.validate_target(&current)?;
        Ok(current)
    }
    /// Loads account-local device policy; backend channel/account settings are applied in addition.
    /// # Errors
    /// Returns corrupt state, revoked account or durable failure.
    pub async fn settings(&self) -> Result<NotificationSettings, NotificationError> {
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move { Ok(ledger::settings(&session).await) })
            .await?
    }
    /// Persists device policy with FULL before returning. All producers consult this same state.
    /// # Errors
    /// Returns revoked account or durable failure.
    pub async fn set_settings(
        &self,
        settings: NotificationSettings,
    ) -> Result<(), NotificationError> {
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move {
                let _serial = session.inner.notifications.serial.lock().await;
                Ok(ledger::save_settings(&session, settings).await)
            })
            .await?
    }
}

pub(super) fn id(raw: Option<&str>) -> Result<Uuid, NotificationError> {
    raw.and_then(|id| id.parse().ok())
        .ok_or(NotificationError::InvalidData)
}
pub(super) fn now_us() -> Result<i64, NotificationError> {
    let micros = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| NotificationError::InvalidData)?
        .as_micros();
    i64::try_from(micros).map_err(|_| NotificationError::InvalidData)
}
