//! Typed notification boundary errors and status; shared policy failures stay distinguishable.

use crate::error::FfiError;
use papo_sdk_ui::sdk;

/// Notification failures never include backend bodies, credentials or platform diagnostic text.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
pub enum FfiNotificationError {
    /// Invalid or foreign identity or incomplete backend evidence.
    #[error("invalid notification data")]
    InvalidData,
    /// The SDK's bounded producer/delivery queue overflowed.
    #[error("notification queue overflow")]
    Overflow,
    /// The foreign consumer explicitly released this capability.
    #[error("notification capability released")]
    Released,
    /// This consumer already has an outstanding delivery request.
    #[error("notification consumer busy")]
    Busy,
    /// The underlying SDK failure retains its actionable category.
    #[error("notification session failed")]
    Session {
        /// Sanitized typed reason.
        reason: FfiError,
    },
    /// A future SDK failure not understood by this binding.
    #[error("unsupported notification failure")]
    Unsupported,
}

impl From<sdk::NotificationError> for FfiNotificationError {
    fn from(value: sdk::NotificationError) -> Self {
        match value {
            sdk::NotificationError::InvalidData => Self::InvalidData,
            sdk::NotificationError::Overflow => Self::Overflow,
            sdk::NotificationError::Session(reason) => Self::Session {
                reason: reason.into(),
            },
            _ => Self::Unsupported,
        }
    }
}

/// Producer health is independent of history/resource readiness.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiNotificationStatus {
    /// The account was revoked.
    Closed,
    /// No producer failure is known.
    Ready,
    /// The producer failed; the inbox can still be retried separately.
    Fault,
    /// A future state has not been interpreted as ready.
    Unsupported,
}

impl From<sdk::NotificationStatus> for FfiNotificationStatus {
    fn from(value: sdk::NotificationStatus) -> Self {
        match value {
            sdk::NotificationStatus::Closed => Self::Closed,
            sdk::NotificationStatus::Ready => Self::Ready,
            sdk::NotificationStatus::Fault => Self::Fault,
            _ => Self::Unsupported,
        }
    }
}
