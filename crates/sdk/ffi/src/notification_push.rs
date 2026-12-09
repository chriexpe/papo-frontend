//! Typed push registration capabilities only; the production Android app remains behind the R5 gate.

use crate::{
    notification_error::FfiNotificationError, notifications::FfiNotifications, secret::SecretBytes,
};
use papo_sdk_ui::sdk;

/// Host-provided provider identity. Tokens use the redacted foreign custom type.
#[derive(Clone, uniffi::Record)]
pub struct FfiPushDevice {
    /// UTF-8 provider token, never an ordinary formatted string or SDK file.
    pub token: SecretBytes,
    /// Actual backend platform string.
    pub platform: String,
    /// Optional non-secret device label.
    pub device_name: Option<String>,
    /// Provider identifier, normally fcm.
    pub provider: String,
    /// Exact backend-supported application/project identifier.
    pub app_id: String,
}

impl TryFrom<FfiPushDevice> for sdk::PushDevice {
    type Error = FfiNotificationError;

    fn try_from(value: FfiPushDevice) -> Result<Self, Self::Error> {
        Ok(Self {
            token: String::from_utf8(value.token.0)
                .map_err(|_| FfiNotificationError::InvalidData)?,
            platform: value.platform,
            device_name: value.device_name,
            provider: value.provider,
            app_id: value.app_id,
        })
    }
}

/// Actual remote ownership result, not evidence of Firebase device delivery.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiPushRegistration {
    /// Backend acknowledged registration.
    Registered,
    /// Backend acknowledged removal or owner-scoped absence.
    Removed,
    /// A write may have committed remotely. Never automatically assume rollback.
    Unknown,
    /// The backend has no supported push configuration for this app.
    AppUnsupported,
    /// A pending cleanup retains the original account's protected recovery capability.
    CleanupPending,
    /// An unestablished old write can affect this token; a different provider token is needed.
    TokenFenced,
    /// A future result which is not interpreted as registered.
    Unsupported,
}

impl From<sdk::PushRegistration> for FfiPushRegistration {
    fn from(value: sdk::PushRegistration) -> Self {
        match value {
            sdk::PushRegistration::Registered => Self::Registered,
            sdk::PushRegistration::Removed => Self::Removed,
            sdk::PushRegistration::Unknown => Self::Unknown,
            sdk::PushRegistration::AppUnsupported => Self::AppUnsupported,
            sdk::PushRegistration::CleanupPending => Self::CleanupPending,
            sdk::PushRegistration::TokenFenced => Self::TokenFenced,
            _ => Self::Unsupported,
        }
    }
}

#[uniffi::export]
impl FfiNotifications {
    /// SDK-owned token rotation. Availability of this binding does not enable shipping SDK push.
    ///
    /// # Errors
    /// Returns invalid UTF-8/token metadata, released or stale ownership, or a definite backend
    /// failure. An ambiguous remote write remains the explicit `Unknown` registration result.
    pub async fn register_push(
        &self,
        device: FfiPushDevice,
    ) -> Result<FfiPushRegistration, FfiNotificationError> {
        Ok(self
            .service()?
            .register_push(device.try_into()?)
            .await?
            .into())
    }

    /// Removes the SDK's current owner registration before disabling delivery or rotating a token.
    ///
    /// # Errors
    /// Returns released/revoked ownership or a definite account/transport failure. Ambiguous removal
    /// remains `Unknown`; the binding does not claim that the backend registration disappeared.
    pub async fn unregister_push(&self) -> Result<FfiPushRegistration, FfiNotificationError> {
        Ok(self.service()?.unregister_push().await?.into())
    }

    /// Resolves owner-scoped removal with a host token after restart/uncertainty.
    ///
    /// # Errors
    /// Returns invalid token metadata, released/stale ownership or definite backend failure.
    /// An uncertain remote write remains the explicit `Unknown` result.
    pub async fn unregister_push_device(
        &self,
        device: FfiPushDevice,
    ) -> Result<FfiPushRegistration, FfiNotificationError> {
        Ok(self
            .service()?
            .unregister_push_device(device.try_into()?)
            .await?
            .into())
    }
}
