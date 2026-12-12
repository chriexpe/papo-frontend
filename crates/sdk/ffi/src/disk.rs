//! Physical allocation and maintenance observation from the single profile-wide SDK budget.

use crate::{
    client::FfiClient, disk_records::FfiDiskReport, error::FfiError,
    history_records::FfiHistoryFailure, media_error::FfiMediaError, subscription::Watch,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Payload-free category for a failed profile-wide measurement or maintenance observation.
#[derive(Clone, uniffi::Enum)]
pub enum FfiDiskFault {
    /// Physical allocation could not be measured.
    Measurement,
    /// Encoded media measurement or eviction failed.
    Media,
    /// Resource-cache maintenance failed.
    ResourceMaintenance,
    /// History retention or physical reclamation failed.
    History,
    /// Session/runtime ownership prevented maintenance.
    Session,
    /// A future category that cannot be interpreted as a successful measurement.
    Unsupported,
}
impl From<sdk::DiskFault> for FfiDiskFault {
    fn from(value: sdk::DiskFault) -> Self {
        match value {
            sdk::DiskFault::Measurement => Self::Measurement,
            sdk::DiskFault::Media => Self::Media,
            sdk::DiskFault::ResourceMaintenance => Self::ResourceMaintenance,
            sdk::DiskFault::History => Self::History,
            sdk::DiskFault::Session => Self::Session,
            _ => Self::Unsupported,
        }
    }
}
/// Latest SDK disk observation; an unavailable measurement is distinct from zero allocation.
#[derive(Clone, uniffi::Enum)]
pub enum FfiDiskStatus {
    /// No completed measurement is currently available.
    Unmeasured,
    /// A physical measurement or maintenance pass completed.
    Measured {
        /// Shared profile-wide accounting result.
        report: FfiDiskReport,
    },
    /// The most recent pass failed and supplies no fabricated replacement total.
    Fault {
        /// Sanitized subsystem that failed.
        reason: FfiDiskFault,
    },
}
/// Typed failure from an explicitly awaited disk measurement or trim operation.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiDiskError {
    /// Physical filesystem allocation could not be measured.
    #[error("disk measurement failed")]
    Measurement,
    /// Media maintenance failed with its original typed cause.
    #[error("disk media maintenance failed")]
    Media {
        /// Encoded media ownership, persistence or eviction failure.
        reason: FfiMediaError,
    },
    /// History maintenance failed with its original typed cause.
    #[error("disk history maintenance failed")]
    History {
        /// History retention or storage failure.
        reason: FfiHistoryFailure,
    },
    /// Client/session ownership prevented the requested pass.
    #[error("disk session failed")]
    Session {
        /// SDK lifecycle or dispatcher failure.
        reason: FfiError,
    },
    /// A future failure category that this binding cannot represent more precisely.
    #[error("unsupported disk failure")]
    Unsupported,
}
impl From<sdk::DiskError> for FfiDiskError {
    fn from(value: sdk::DiskError) -> Self {
        match value {
            sdk::DiskError::Measurement => Self::Measurement,
            sdk::DiskError::Media(reason) => Self::Media {
                reason: reason.into(),
            },
            sdk::DiskError::History(reason) => Self::History {
                reason: reason.into(),
            },
            sdk::DiskError::Session(reason) => Self::Session {
                reason: reason.into(),
            },
            _ => Self::Unsupported,
        }
    }
}
/// Coalescing observation of the existing profile budget owner; creates no maintenance worker.
#[derive(uniffi::Object)]
pub struct FfiDiskSubscription {
    updates: Watch<sdk::DiskStatus>,
}
#[uniffi::export]
impl FfiDiskSubscription {
    /// Returns the initial/latest disk state, or `None` when this observer closes.
    ///
    /// # Errors
    /// Returns `Busy` if another pull on this observer is pending.
    pub async fn next(&self) -> Result<Option<FfiDiskStatus>, FfiError> {
        Ok(self.updates.next().await?.map(|value| match value {
            sdk::DiskStatus::Unmeasured => FfiDiskStatus::Unmeasured,
            sdk::DiskStatus::Measured(report) => FfiDiskStatus::Measured {
                report: report.into(),
            },
            sdk::DiskStatus::Fault(reason) => FfiDiskStatus::Fault {
                reason: reason.into(),
            },
        }))
    }
    /// Releases this observer and wakes its pending pull without canceling shared maintenance.
    pub fn cancel(&self) {
        self.updates.close();
    }
}
#[uniffi::export]
impl FfiClient {
    /// Clears media references for each signed-in account using the existing shared interaction.
    /// False preserves a partial clear; staged/outgoing pins and unverified accounts are untouched.
    /// # Errors
    /// Returns the shared closed-client failure before starting, without a fabricated success.
    pub async fn clear_signed_in_media_cache(&self) -> Result<bool, FfiError> {
        Ok(papo_sdk_ui::clear_signed_in_media_cache(&self.handle).await?)
    }

    /// Observes existing measurements without triggering a fresh filesystem walk.
    pub fn observe_disk(&self) -> Arc<FfiDiskSubscription> {
        Arc::new(FfiDiskSubscription {
            updates: Watch::new(self.handle.subscribe_disk()),
        })
    }
    /// Measures the SDK profile's physical allocation on its existing runtime.
    ///
    /// # Errors
    /// Preserves physical measurement, media and client/session failures.
    pub async fn disk_usage(&self) -> Result<FfiDiskReport, FfiDiskError> {
        Ok(self.handle.disk_usage().await?.into())
    }
    /// Runs bounded SDK retention/eviction and reports actual resulting physical allocation.
    /// Protected outgoing work remains subject to its independent outgoing budget.
    ///
    /// # Errors
    /// Preserves measurement, media, history and client/session failures; no reclaimed total is invented.
    pub async fn trim_disk(&self) -> Result<FfiDiskReport, FfiDiskError> {
        Ok(self.handle.trim_disk().await?.into())
    }
}
