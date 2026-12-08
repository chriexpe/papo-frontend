//! Physical allocation and maintenance observation from the single profile-wide SDK budget.

use crate::{
    client::FfiClient, disk_records::FfiDiskReport, error::FfiError,
    history_records::FfiHistoryFailure, media_error::FfiMediaError, subscription::Watch,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

#[derive(Clone, uniffi::Enum)]
pub enum FfiDiskFault {
    Measurement,
    Media,
    ResourceMaintenance,
    History,
    Session,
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
#[derive(Clone, uniffi::Enum)]
pub enum FfiDiskStatus {
    Unmeasured,
    Measured { report: FfiDiskReport },
    Fault { reason: FfiDiskFault },
}
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiDiskError {
    #[error("disk measurement failed")]
    Measurement,
    #[error("disk media maintenance failed")]
    Media { reason: FfiMediaError },
    #[error("disk history maintenance failed")]
    History { reason: FfiHistoryFailure },
    #[error("disk session failed")]
    Session { reason: FfiError },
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
#[derive(uniffi::Object)]
pub struct FfiDiskSubscription {
    updates: Watch<sdk::DiskStatus>,
}
#[uniffi::export]
impl FfiDiskSubscription {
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
    pub fn cancel(&self) {
        self.updates.close();
    }
}
#[uniffi::export]
impl FfiClient {
    pub fn observe_disk(&self) -> Arc<FfiDiskSubscription> {
        Arc::new(FfiDiskSubscription {
            updates: Watch::new(self.handle.subscribe_disk()),
        })
    }
    pub async fn disk_usage(&self) -> Result<FfiDiskReport, FfiDiskError> {
        Ok(self.handle.disk_usage().await?.into())
    }
    pub async fn trim_disk(&self) -> Result<FfiDiskReport, FfiDiskError> {
        Ok(self.handle.trim_disk().await?.into())
    }
}
