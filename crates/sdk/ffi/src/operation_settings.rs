//! Typed account operations; the shared SDK owns dispatch, authorization and refresh semantics.

use crate::{
    identity::parse_uuid,
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operation_wire::{FfiUpdateChannelUserSettingRequest, FfiUpdateUserSettingsRequest},
    operations::FfiOperations,
};

#[uniffi::export]
impl FfiOperations {
    /// Replaces backend account configuration, without changing local device overrides.
    /// Waits for any other configuration save of this account, so none lands between a
    /// switch change's read-back and its save.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain dispatch; never retries.
    pub async fn update_user_settings(
        &self,
        request: FfiUpdateUserSettingsRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner.update_user_settings(request.into()).await?,
            |value| FfiOperationValue::UserSettings {
                value: value.into(),
            },
        ))
    }
    /// Updates this account's notification policy for a backend channel.
    /// The backend validates self-ownership, channel existence and the requested mode.
    /// DM settings have no backend readback: success returns a refresh Unavailable warning.
    /// Device DM suppression remains in the shared `NotificationService` settings.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain dispatch; never retries.
    pub async fn update_channel_settings(
        &self,
        channel_id: String,
        request: FfiUpdateChannelUserSettingRequest,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .update_channel_settings(parse_uuid(&channel_id)?, request.into())
                .await?,
            |value| FfiOperationValue::ChannelSettings {
                value: value.into(),
            },
        ))
    }
    /// Saves one notification switch and keeps every other setting as the server holds it.
    /// The backend replaces the whole configuration, so it is read back first (`whoami`) and
    /// the switch is set on that copy. A configuration the read-back does not state in full is
    /// never completed with guesses: the change is refused instead. Changes of one account run
    /// one at a time, as every configuration save does, each merged over what the one before it
    /// saved. The confirmed policy is
    /// then read again into `crate::NotificationService::account_notifications`.
    /// # Errors
    /// Returns the read-back's failure, `InvalidData` when it is incomplete, or the save's
    /// typed rejection, stale generation or uncertain dispatch; never retries.
    pub async fn change_notification_switch(
        &self,
        change: FfiNotificationSwitch,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner.change_notification_switch(change.into()).await?,
            |value| FfiOperationValue::UserSettings {
                value: value.into(),
            },
        ))
    }
}

/// One server-side account notification switch, merged by the SDK over authoritative settings.
#[derive(Clone, uniffi::Enum)]
pub enum FfiNotificationSwitch {
    /// Whether server-side account notifications are enabled.
    Enabled {
        /// Desired backend switch value.
        value: bool,
    },
    /// Whether the backend notifies mentions and replies.
    Mentions {
        /// Desired backend switch value.
        value: bool,
    },
    /// Whether notification previews may include the message.
    MessagePreview {
        /// Desired backend switch value.
        value: bool,
    },
    /// Whether account notifications request sound.
    Sound {
        /// Desired backend switch value.
        value: bool,
    },
}
impl From<FfiNotificationSwitch> for papo_sdk_ui::sdk::operations::settings::NotificationSwitch {
    fn from(value: FfiNotificationSwitch) -> Self {
        match value {
            FfiNotificationSwitch::Enabled { value } => Self::Enabled(value),
            FfiNotificationSwitch::Mentions { value } => Self::Mentions(value),
            FfiNotificationSwitch::MessagePreview { value } => Self::MessagePreview(value),
            FfiNotificationSwitch::Sound { value } => Self::Sound(value),
        }
    }
}
