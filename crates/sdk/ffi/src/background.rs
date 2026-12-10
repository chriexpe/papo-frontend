//! SDK-owned bounded background catch-up and interactive preemption; native scheduling stays Android-owned.

use crate::{
    client::FfiClient, error::FfiError, identity::FfiAccountId,
    notification_records::FfiNotificationDelivery,
};
use papo_sdk_ui::sdk;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

#[cfg(test)]
mod tests;

/// Native scheduler cancellation, distinct from account removal and client shutdown.
#[derive(uniffi::Object)]
pub struct FfiBackgroundCancellation {
    cancel: CancellationToken,
}

#[uniffi::export]
impl FfiBackgroundCancellation {
    /// Creates an independent scheduler cancellation capability.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            cancel: CancellationToken::new(),
        })
    }

    /// Requests cancellation; actual SDK/native completion remains observable in the await.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }
}

/// Interactive ownership preempts background work until explicitly released or dropped.
#[derive(uniffi::Object)]
pub struct FfiInteractiveSync {
    inner: Mutex<Option<sdk::InteractiveSyncGuard>>,
}

#[uniffi::export]
impl FfiInteractiveSync {
    /// Releases only this guard. Other interactive owners still prevent background admission.
    pub fn release(&self) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }
}

/// Sanitized shared per-account result; no native scheduler policy is fabricated.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiBackgroundOutcome {
    /// Current bounded segment reconciled.
    Complete,
    /// More pages remain for another bounded invocation.
    More,
    /// This account failed independently.
    Failed,
    /// Interactive ownership replaced the run.
    Preempted,
    /// The SDK deadline or caller cancellation interrupted the run.
    Interrupted,
    /// A future result which is not counted as complete.
    Unsupported,
}

impl From<sdk::BackgroundOutcome> for FfiBackgroundOutcome {
    fn from(value: sdk::BackgroundOutcome) -> Self {
        match value {
            sdk::BackgroundOutcome::Complete => Self::Complete,
            sdk::BackgroundOutcome::More => Self::More,
            sdk::BackgroundOutcome::Failed => Self::Failed,
            sdk::BackgroundOutcome::Preempted => Self::Preempted,
            sdk::BackgroundOutcome::Interrupted => Self::Interrupted,
            _ => Self::Unsupported,
        }
    }
}

/// One account's actual background outcome.
#[derive(Clone, uniffi::Record)]
pub struct FfiBackgroundAccount {
    /// Source account.
    pub account: FfiAccountId,
    /// Independent result.
    pub outcome: FfiBackgroundOutcome,
}

/// SDK-claimed deliveries and account results, without a second Kotlin delivery ledger.
#[derive(Clone, uniffi::Record)]
pub struct FfiBackgroundReport {
    /// Independent per-account outcomes.
    pub accounts: Vec<FfiBackgroundAccount>,
    /// FULL-claimed platform handoffs; validate each before presentation.
    pub deliveries: Vec<Arc<FfiNotificationDelivery>>,
}

impl FfiBackgroundReport {
    fn from_sdk(value: sdk::BackgroundReport, client: &sdk::ClientHandle) -> Self {
        Self {
            accounts: value
                .accounts
                .into_iter()
                .map(|row| FfiBackgroundAccount {
                    account: row.account.into(),
                    outcome: row.outcome.into(),
                })
                .collect(),
            deliveries: value
                .deliveries
                .into_iter()
                .map(|inner| {
                    let source = client
                        .session(inner.target.account)
                        .map_err(sdk::NotificationError::from)
                        .and_then(|session| {
                            session.notifications().validate_target(&inner.target)?;
                            Ok(session)
                        })
                        .map_err(Into::into);
                    FfiNotificationDelivery::new(inner, source)
                })
                .collect(),
        }
    }
}

#[uniffi::export]
impl FfiClient {
    /// Holds the SDK's existing interactive preemption capability; does not open another transport.
    ///
    /// # Errors
    /// Returns `Closed` when the original client no longer admits work.
    pub fn interactive_sync(&self) -> Result<Arc<FfiInteractiveSync>, FfiError> {
        if self.handle.is_closed() {
            return Err(FfiError::Closed);
        }
        Ok(Arc::new(FfiInteractiveSync {
            inner: Mutex::new(Some(self.handle.interactive_sync())),
        }))
    }

    /// Bounded catch-up using the original client runtime. Cancellation of the foreign await also
    /// cancels the SDK's independently dispatched work through its existing cancel-on-drop guard.
    ///
    /// # Errors
    /// Returns an unrepresentable deadline or shared client/dispatcher failure. Independent account
    /// failures and interrupted bounded work remain explicit outcomes in a successful report.
    pub async fn background_sync(
        &self,
        timeout_ms: u64,
        cancellation: Arc<FfiBackgroundCancellation>,
    ) -> Result<FfiBackgroundReport, FfiError> {
        let deadline = tokio::time::Instant::now()
            .checked_add(Duration::from_millis(timeout_ms))
            .ok_or(FfiError::InvalidInput)?;
        let report = self
            .handle
            .background_sync_cancelable(deadline, cancellation.cancel.clone())
            .await?;
        Ok(FfiBackgroundReport::from_sdk(report, &self.handle))
    }

    /// Uses a push payload only as an account wake hint, then fetches authoritative SDK records.
    ///
    /// # Errors
    /// Returns malformed account identity, an unrepresentable deadline, explicit scheduler
    /// cancellation or shared SDK admission/dispatch failures. It never switches to another account.
    pub async fn push_wake(
        &self,
        account: FfiAccountId,
        timeout_ms: u64,
        cancellation: Arc<FfiBackgroundCancellation>,
    ) -> Result<FfiBackgroundReport, FfiError> {
        let account = account.try_into()?;
        let deadline = tokio::time::Instant::now()
            .checked_add(Duration::from_millis(timeout_ms))
            .ok_or(FfiError::InvalidInput)?;
        tokio::select! {
            biased;
            () = cancellation.cancel.cancelled() => Err(FfiError::Cancelled),
            report = self.handle.push_wake(account, deadline) => {
                Ok(FfiBackgroundReport::from_sdk(report?, &self.handle))
            },
        }
    }
}
