//! Typed device-mute operations and cancellable committed-settings pulls; scheduling stays in the SDK.

use crate::{
    error::FfiError,
    identity::parse_uuid,
    notification_error::FfiNotificationError,
    notification_settings::{FfiChannelMute, FfiNotificationSettings},
    notifications::FfiNotifications,
    observation::CancelObservation,
    subscription::PullStream,
};
use futures_util::stream;
use papo_sdk_ui::sdk;

/// An exact-session observation of committed local policy, including automatic mute retirement.
#[derive(uniffi::Object)]
pub struct FfiNotificationSettingsSubscription {
    inner: PullStream<Result<sdk::NotificationSettings, sdk::NotificationError>>,
}

impl FfiNotificationSettingsSubscription {
    pub(crate) fn new(subscription: sdk::NotificationSettingsSubscription) -> Self {
        let values = stream::unfold(Some(subscription), |subscription| async move {
            let mut subscription = subscription?;
            Some(match subscription.next().await {
                Ok(settings) => (Ok(settings), Some(subscription)),
                Err(error) => (Err(error), None),
            })
        });
        Self {
            inner: PullStream::new(values),
        }
    }
}

impl CancelObservation for FfiNotificationSettingsSubscription {
    fn cancel_observation(&self) {
        self.inner.close();
    }
}

#[uniffi::export]
impl FfiNotificationSettingsSubscription {
    /// Returns the initial committed image, then coalesced changes. `None` means cancelled/ended.
    ///
    /// # Errors
    /// Returns `Busy` for overlapping pulls, or the SDK's typed policy/ownership failure.
    pub async fn next(&self) -> Result<Option<FfiNotificationSettings>, FfiNotificationError> {
        let next = self.inner.next().await.map_err(|reason| match reason {
            FfiError::Busy => FfiNotificationError::Busy,
            reason => FfiNotificationError::Session { reason },
        })?;
        match next {
            Some(Ok(settings)) => Ok(Some(settings.into())),
            Some(Err(error)) => Err(error.into()),
            None => Ok(None),
        }
    }

    /// Immediately releases a parked observation; no policy state is changed.
    pub fn cancel(&self) {
        self.inner.close();
    }
}

#[uniffi::export]
impl FfiNotifications {
    /// Atomically replaces one device-local channel mute, or explicitly unmutes with `None`.
    /// An elapsed deadline means unmute; Kotlin owns no timer or alternate policy authority.
    ///
    /// # Errors
    /// Returns invalid identity/mute, released or revoked ownership, clock or durable failure.
    pub async fn set_channel_mute(
        &self,
        channel_id: String,
        mute: Option<FfiChannelMute>,
    ) -> Result<(), FfiNotificationError> {
        let service = self.service()?;
        let channel = parse_uuid(&channel_id).map_err(|_| FfiNotificationError::InvalidData)?;
        let mute = mute.map(TryInto::try_into).transpose()?;
        Ok(service.set_channel_mute(channel, mute).await?)
    }
}
