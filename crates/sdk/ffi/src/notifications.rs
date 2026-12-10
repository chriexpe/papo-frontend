//! Exact-session notification services; claims, suppression, read state and retry remain in the SDK.

use crate::{
    error::FfiError,
    identity::parse_uuid,
    notification_device::FfiNotificationSettingsSubscription,
    notification_error::{FfiNotificationError, FfiNotificationStatus},
    notification_records::{
        FfiInboxCursor, FfiInboxPage, FfiNotificationDelivery, FfiNotificationDiagnostics,
        FfiNotificationRecord, FfiNotificationTarget,
    },
    notification_settings::{FfiAccountNotificationEvent, FfiNotificationSettings},
    notification_text::FfiNotificationText,
    observation::{CancelObservation, Observations},
    session::FfiSession,
    subscription::{PullStream, Watch},
};
use futures_util::stream;
use papo_sdk_ui::sdk;
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

struct Owner {
    session: sdk::Session,
    service: sdk::NotificationService,
    observations: Observations,
}

/// One exact account incarnation and one foreign delivery consumer, never an Android policy engine.
#[derive(uniffi::Object)]
pub struct FfiNotifications {
    owner: Mutex<Option<Owner>>,
    deliveries: PullStream<Result<sdk::NotificationDelivery, sdk::NotificationError>>,
}

impl FfiNotifications {
    pub(crate) fn from_session(session: sdk::Session) -> Arc<Self> {
        let service = session.notifications();
        let deliveries = stream::unfold(Some(service.clone()), |service| async move {
            let service = service?;
            Some(match service.next_delivery().await {
                Ok(delivery) => (Ok(delivery), Some(service)),
                Err(error) => (Err(error), None),
            })
        });
        Arc::new(Self {
            owner: Mutex::new(Some(Owner {
                session,
                service,
                observations: Observations::default(),
            })),
            deliveries: PullStream::new(deliveries),
        })
    }

    pub(crate) fn original_session(&self) -> Result<sdk::Session, FfiNotificationError> {
        self.with_owner(|owner| owner.session.clone())
    }

    pub(crate) fn service(&self) -> Result<sdk::NotificationService, FfiNotificationError> {
        self.with_owner(|owner| owner.service.clone())
    }

    fn with_owner<T>(
        &self,
        action: impl FnOnce(&mut Owner) -> T,
    ) -> Result<T, FfiNotificationError> {
        let mut owner = self
            .owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let owner = owner.as_mut().ok_or(FfiNotificationError::Released)?;
        if owner.session.is_closed() {
            return Err(FfiNotificationError::Session {
                reason: FfiError::Closed,
            });
        }
        Ok(action(owner))
    }
}

#[uniffi::export]
impl FfiSession {
    /// Acquires this session's existing policy/inbox/claim capability.
    ///
    /// # Errors
    /// Returns `Closed` after this exact session incarnation has been revoked.
    pub fn notifications(&self) -> Result<Arc<FfiNotifications>, FfiError> {
        self.ensure_open()?;
        Ok(FfiNotifications::from_session(self.inner.clone()))
    }
}

#[uniffi::export]
impl FfiNotifications {
    /// Reads the authoritative inbox without claiming alerts or acknowledging messages.
    ///
    /// # Errors
    /// Returns released/revoked ownership, malformed backend pages, authentication or request errors.
    pub async fn inbox(
        &self,
        cursor: Option<FfiInboxCursor>,
    ) -> Result<FfiInboxPage, FfiNotificationError> {
        Ok(self.service()?.inbox(cursor.map(Into::into)).await?.into())
    }

    /// Explicit read acknowledgement for original account/generation-qualified rows only.
    ///
    /// # Errors
    /// Rejects foreign/stale rows, malformed IDs and batches beyond the SDK limit, and preserves
    /// released ownership or backend failure. The SDK does not automatically retry the mutation.
    pub async fn mark_read(
        &self,
        records: Vec<Arc<FfiNotificationRecord>>,
    ) -> Result<(), FfiNotificationError> {
        let records = records
            .iter()
            .map(|row| row.inner.clone())
            .collect::<Vec<_>>();
        Ok(self.service()?.mark_read(&records).await?)
    }

    /// Resolves an inbox row without implying that its message has been seen.
    ///
    /// # Errors
    /// Returns released ownership, foreign/stale row provenance or missing/inaccessible channel data.
    pub fn target(
        &self,
        record: &Arc<FfiNotificationRecord>,
    ) -> Result<Arc<FfiNotificationTarget>, FfiNotificationError> {
        Ok(Arc::new(FfiNotificationTarget {
            inner: self.service()?.target(&record.inner)?,
        }))
    }

    /// Checks the original admitted account and epoch immediately before OS presentation.
    ///
    /// # Errors
    /// Returns released ownership, a foreign account, stale generation or missing/inaccessible channel.
    pub fn validate_target(
        &self,
        target: &Arc<FfiNotificationTarget>,
    ) -> Result<(), FfiNotificationError> {
        Ok(self.service()?.validate_target(&target.inner)?)
    }

    /// Transfers an independently owned wrapper for this validated target's original session.
    /// The wrapper remains revocable and never reacquires an account by registry identity.
    ///
    /// # Errors
    /// Rejects released ownership, a foreign target, stale generation or inaccessible channel.
    pub fn session_for_target(
        &self,
        target: &Arc<FfiNotificationTarget>,
    ) -> Result<Arc<FfiSession>, FfiNotificationError> {
        self.with_owner(|owner| {
            owner.service.validate_target(&target.inner)?;
            Ok(FfiSession::from_sdk(owner.session.clone()))
        })?
    }

    /// Revalidates a tap after reconnect within this exact session; never retargets a replacement account.
    ///
    /// # Errors
    /// Returns released/revoked ownership, a foreign account or a channel that current evidence
    /// does not allow this session to read.
    pub fn current_target(
        &self,
        target: &Arc<FfiNotificationTarget>,
    ) -> Result<Arc<FfiNotificationTarget>, FfiNotificationError> {
        Ok(Arc::new(FfiNotificationTarget {
            inner: self.service()?.current_target(&target.inner)?,
        }))
    }

    /// Reports only foreground-visible channels. The SDK owns suppression and all read policy.
    ///
    /// # Errors
    /// Returns invalid channel identities, released ownership or a revoked session.
    pub fn set_visible_channels(
        &self,
        channel_ids: Vec<String>,
    ) -> Result<(), FfiNotificationError> {
        let channels = channel_ids
            .into_iter()
            .map(|id| parse_uuid(&id))
            .collect::<Result<BTreeSet<_>, _>>()
            .map_err(|_| FfiNotificationError::InvalidData)?;
        Ok(self.service()?.set_visible_channels(channels)?)
    }

    /// Consumes one already FULL-claimed handoff. Multiple service objects compete for one SDK queue.
    ///
    /// # Errors
    /// Returns `Busy` for an overlapping pull, `Released` after consumer closure or the original
    /// session failure. A failed delivery await never manufactures a new durable claim.
    pub async fn next_delivery(
        &self,
    ) -> Result<Arc<FfiNotificationDelivery>, FfiNotificationError> {
        let delivery = self
            .deliveries
            .next()
            .await
            .map_err(|reason| match reason {
                FfiError::Busy => FfiNotificationError::Busy,
                reason => FfiNotificationError::Session { reason },
            })?
            .ok_or(FfiNotificationError::Released)??;
        let source = self.original_session().and_then(|session| {
            session.notifications().validate_target(&delivery.target)?;
            Ok(session)
        });
        Ok(FfiNotificationDelivery::new(delivery, source))
    }

    /// Builds shared sender/place/snippet facts only after validating the handoff's provenance.
    ///
    /// # Errors
    /// Returns released ownership, foreign/stale target evidence or a resource generation that no
    /// longer matches the original delivery. No text is built from a replacement account's state.
    pub fn delivery_text(
        &self,
        delivery: &Arc<FfiNotificationDelivery>,
    ) -> Result<FfiNotificationText, FfiNotificationError> {
        let (service, resources) = self.with_owner(|owner| {
            (
                owner.service.clone(),
                Arc::clone(&owner.session.subscribe_resources().borrow()),
            )
        })?;
        service.validate_target(&delivery.inner.target)?;
        if resources.generation != delivery.inner.target.generation {
            return Err(FfiNotificationError::Session {
                reason: FfiError::Superseded,
            });
        }
        Ok(papo_sdk_ui::notification_text(&delivery.inner, &resources).into())
    }

    /// Reads the SDK's actual bounded-queue diagnostics without opening a second delivery path.
    ///
    /// # Errors
    /// Returns released consumer ownership or a closed original session.
    pub fn diagnostics(&self) -> Result<FfiNotificationDiagnostics, FfiNotificationError> {
        Ok(self.service()?.diagnostics().into())
    }

    /// Loads this device/account policy; backend policy is applied independently by the SDK.
    ///
    /// # Errors
    /// Returns released/revoked ownership, corrupt policy state or durable/read-worker failure.
    pub async fn settings(&self) -> Result<FfiNotificationSettings, FfiNotificationError> {
        Ok(self.service()?.settings().await?.into())
    }

    /// Commits device policy with the SDK's durable acknowledgement semantics.
    ///
    /// # Errors
    /// Returns invalid/duplicate channel policy identities, released/revoked ownership or durable
    /// storage failure. Returning successfully acknowledges the SDK's FULL state commit.
    pub async fn set_settings(
        &self,
        settings: FfiNotificationSettings,
    ) -> Result<(), FfiNotificationError> {
        Ok(self.service()?.set_settings(settings.try_into()?).await?)
    }

    /// Follows the existing coalesced producer-status watch.
    ///
    /// # Errors
    /// Returns released consumer ownership or a closed original session.
    pub fn observe_status(
        &self,
    ) -> Result<Arc<FfiNotificationStatusSubscription>, FfiNotificationError> {
        self.with_owner(|owner| {
            let subscription = Arc::new(FfiNotificationStatusSubscription {
                inner: Watch::new(owner.service.subscribe_status()),
            });
            owner.observations.register_owner(&subscription);
            subscription
        })
    }

    /// Follows unknown/confirmed account switches without duplicating renewal or backend settings.
    ///
    /// # Errors
    /// Returns released consumer ownership or a closed original session.
    pub fn observe_account_settings(
        &self,
    ) -> Result<Arc<FfiAccountNotificationSubscription>, FfiNotificationError> {
        self.with_owner(|owner| {
            let subscription = Arc::new(FfiAccountNotificationSubscription {
                inner: Watch::new(owner.service.subscribe_account_notifications()),
            });
            owner.observations.register_owner(&subscription);
            subscription
        })
    }

    /// Follows committed device settings and mute expiry through the SDK's existing policy signal.
    ///
    /// # Errors
    /// Returns released ownership or a closed original session.
    pub fn observe_settings(
        &self,
    ) -> Result<Arc<FfiNotificationSettingsSubscription>, FfiNotificationError> {
        self.with_owner(|owner| {
            let subscription = Arc::new(FfiNotificationSettingsSubscription::new(
                owner.service.subscribe_settings(),
            ));
            owner.observations.register_owner(&subscription);
            subscription
        })
    }

    /// Stops this consumer and its observations; does not mutate global notification policy.
    pub fn release(&self) {
        self.deliveries.close();
        self.owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }
}

impl Drop for FfiNotifications {
    fn drop(&mut self) {
        self.deliveries.close();
    }
}

/// Cancellable producer-health observation.
#[derive(uniffi::Object)]
pub struct FfiNotificationStatusSubscription {
    inner: Watch<sdk::NotificationStatus>,
}

impl CancelObservation for FfiNotificationStatusSubscription {
    fn cancel_observation(&self) {
        self.inner.close();
    }
}

#[uniffi::export]
impl FfiNotificationStatusSubscription {
    /// Initial status, followed by coalesced updates; None means observation closure.
    ///
    /// # Errors
    /// Returns `Busy` when another pull on this subscription remains pending.
    pub async fn next(&self) -> Result<Option<FfiNotificationStatus>, FfiError> {
        Ok(self.inner.next().await?.map(Into::into))
    }
    /// Drops the SDK watch immediately.
    pub fn cancel(&self) {
        self.inner.close();
    }
}

/// Cancellable backend account-policy observation.
#[derive(uniffi::Object)]
pub struct FfiAccountNotificationSubscription {
    inner: Watch<Option<sdk::AccountNotifications>>,
}

impl CancelObservation for FfiAccountNotificationSubscription {
    fn cancel_observation(&self) {
        self.inner.close();
    }
}

#[uniffi::export]
impl FfiAccountNotificationSubscription {
    /// Initial unknown/confirmed policy, followed by coalesced updates; None means closure.
    ///
    /// # Errors
    /// Returns `Busy` when another pull on this subscription remains pending.
    pub async fn next(&self) -> Result<Option<FfiAccountNotificationEvent>, FfiError> {
        Ok(self.inner.next().await?.map(Into::into))
    }
    /// Drops the SDK watch immediately.
    pub fn cancel(&self) {
        self.inner.close();
    }
}
