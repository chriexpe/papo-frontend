//! Owns acknowledged server-side account/channel settings; device preferences belong to clients.
//!
//! The backend replaces the whole account configuration on every save, and a field the
//! request leaves out is saved as its zero value, so a change of one notification switch
//! (`change_notification_switch`) is merged over the configuration as the server holds it
//! now. Every configuration save of an account runs one at a time.

use papo_api::{
    Uuid,
    wire::{Display, Notifications, UserConfig},
};

pub use papo_api::wire::{
    ChannelUserSetting, UpdateChannelUserSettingRequest, UpdateUserSettingsRequest, UserSettings,
};

use super::{OperationError, OperationReceipt, Operations, Refresh};
use crate::{ClientError, Generated, Session};

/// One of the account's notification switches (`notifications.*`) set to a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotificationSwitch {
    /// `notifications.enabled`: notify at all.
    Enabled(bool),
    /// `notifications.mentions`: notify mentions and replies.
    Mentions(bool),
    /// `notifications.messagePreview`: show the message in the notification.
    MessagePreview(bool),
    /// `notifications.sound`: play the notification sound.
    Sound(bool),
}

/// One backend display field, merged over a complete authoritative account configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DisplayChange {
    /// Native account text-size choice.
    FontSize(String),
    /// Backend message spacing choice; local-only layouts do not use this field.
    MessageDensity(String),
    /// Show message timestamps.
    ShowTimestamps(bool),
    /// Show message author avatars.
    ShowAvatars(bool),
}

impl Operations {
    /// Reads the exact original account's configuration, preserving absent backend evidence.
    /// # Errors
    /// Returns identity, unavailable session, read or replaced-generation failures.
    pub async fn account_config(&self) -> Result<Generated<Option<UserConfig>>, OperationError> {
        let read = read_config(&self.session).await?;
        if self
            .expected_generation
            .is_some_and(|expected| expected != read.generation)
        {
            return Err(ClientError::Superseded.into());
        }
        Ok(read)
    }

    /// Changes one display field under the same whole-configuration serialization as notifications.
    /// Every untouched field must be stated by the read-back; no default is written for missing data.
    /// # Errors
    /// Returns incomplete configuration, definite rejection or an uncertain dispatched outcome.
    pub async fn change_display(
        &self,
        change: DisplayChange,
    ) -> Result<OperationReceipt<UserSettings>, OperationError> {
        let _settings = self.session.inner.settings_serial.lock().await;
        let original = self.for_batch();
        let read = original.account_config().await?;
        let config = with_display(read.value.ok_or(OperationError::InvalidData)?, change)?;
        original
            .save_settings(UpdateUserSettingsRequest { config })
            .await
    }

    /// Replaces backend account configuration, without changing local device overrides.
    /// Waits for any other configuration save of this account, so none lands between a
    /// switch change's read-back and its save.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain dispatch; never retries.
    pub async fn update_user_settings(
        &self,
        request: UpdateUserSettingsRequest,
    ) -> Result<OperationReceipt<UserSettings>, OperationError> {
        let _settings = self.session.inner.settings_serial.lock().await;
        self.save_settings(request).await
    }

    /// The save itself; the caller holds `settings_serial`.
    async fn save_settings(
        &self,
        request: UpdateUserSettingsRequest,
    ) -> Result<OperationReceipt<UserSettings>, OperationError> {
        self.mutate(
            move |rest| async move { rest.update_user_settings(&request).await },
            Refresh::Policy,
        )
        .await
    }

    /// Saves one notification switch and keeps every other setting as the server holds it.
    /// The backend replaces the whole configuration, so it is read back first (`whoami`) and
    /// the switch is set on that copy. A configuration the read-back does not state in full is
    /// never completed with guesses: the change is refused instead. Changes of one account run
    /// one at a time, as every configuration save does, each merged over what the one before it
    /// saved. The confirmed policy is
    /// then read again into [`crate::NotificationService::account_notifications`].
    /// # Errors
    /// Returns the read-back's failure, `InvalidData` when it is incomplete, or the save's
    /// typed rejection, stale generation or uncertain dispatch; never retries.
    pub async fn change_notification_switch(
        &self,
        switch: NotificationSwitch,
    ) -> Result<OperationReceipt<UserSettings>, OperationError> {
        // A second change waits for this one to be saved, then reads it back.
        let _settings = self.session.inner.settings_serial.lock().await;
        let read = read_config(&self.session).await?;
        if self
            .expected_generation
            .is_some_and(|expected| expected != read.generation)
        {
            return Err(ClientError::Superseded.into());
        }
        let config = with_switch(read.value.ok_or(OperationError::InvalidData)?, switch)?;
        self.save_settings(UpdateUserSettingsRequest { config })
            .await
    }

    /// Updates this account's notification policy for a backend channel.
    /// The backend validates self-ownership, channel existence and the requested mode.
    /// DM settings have no backend readback: success returns a refresh Unavailable warning.
    /// Device DM suppression remains in the shared `NotificationService` settings.
    /// # Errors
    /// Returns typed rejection, stale generation, or uncertain dispatch; never retries.
    pub async fn update_channel_settings(
        &self,
        channel: Uuid,
        request: UpdateChannelUserSettingRequest,
    ) -> Result<OperationReceipt<ChannelUserSetting>, OperationError> {
        let user = self.session.account().user();
        self.mutate(
            move |rest| async move {
                rest.update_channel_user_setting(channel, user, &request)
                    .await
            },
            Refresh::ChannelSettings(channel),
        )
        .await
    }
}

/// The account's configuration as the server holds it now, stamped with the generation that
/// read it; None when the server stated none.
async fn read_config(session: &Session) -> Result<Generated<Option<UserConfig>>, ClientError> {
    let session = session.clone();
    let token = session.inner.tasks.token();
    session
        .client
        .clone()
        .dispatch(async move {
            let _token = token;
            let epoch = session.inner.epochs.current();
            session.inner.epochs.validate(epoch.generation)?;
            let read = async {
                let rest = crate::scoped_request::authenticated(&session, &epoch).await?;
                let who = session.client.inner.request(rest.whoami()).await?;
                if who.id.as_deref().and_then(|id| id.parse().ok())
                    != Some(session.account().user())
                {
                    return Err(ClientError::Identity);
                }
                Ok(who.settings.and_then(|settings| settings.config))
            };
            let value = tokio::select! {
                biased;
                () = session.inner.root.cancelled() => Err(ClientError::Closed),
                () = epoch.cancel.cancelled() => Err(ClientError::Superseded),
                result = read => result,
            }?;
            session.inner.epochs.validate(epoch.generation)?;
            Ok(Generated {
                generation: epoch.generation,
                value,
            })
        })
        .await
}

/// `config` with `switch` set. Every field the backend saves must be stated: a missing one
/// would be saved as its zero value, so the change is refused instead.
fn with_switch(
    config: UserConfig,
    switch: NotificationSwitch,
) -> Result<UserConfig, OperationError> {
    let mut config = complete_config(config)?;
    let notifications = config
        .notifications
        .as_mut()
        .ok_or(OperationError::InvalidData)?;
    match switch {
        NotificationSwitch::Enabled(on) => notifications.enabled = Some(on),
        NotificationSwitch::Mentions(on) => notifications.mentions = Some(on),
        NotificationSwitch::MessagePreview(on) => notifications.message_preview = Some(on),
        NotificationSwitch::Sound(on) => notifications.sound = Some(on),
    }
    Ok(config)
}

fn with_display(config: UserConfig, change: DisplayChange) -> Result<UserConfig, OperationError> {
    let mut config = complete_config(config)?;
    let display = config.display.as_mut().ok_or(OperationError::InvalidData)?;
    match change {
        DisplayChange::FontSize(value) => display.font_size = Some(value),
        DisplayChange::MessageDensity(value) => display.message_density = Some(value),
        DisplayChange::ShowTimestamps(value) => display.show_timestamps = Some(value),
        DisplayChange::ShowAvatars(value) => display.show_avatars = Some(value),
    }
    Ok(config)
}

fn complete_config(config: UserConfig) -> Result<UserConfig, OperationError> {
    let complete = |notifications: &Notifications, display: &Display| {
        notifications.enabled.is_some()
            && notifications.mentions.is_some()
            && notifications.message_preview.is_some()
            && notifications.sound.is_some()
            && display.font_size.is_some()
            && display.message_density.is_some()
            && display.show_timestamps.is_some()
            && display.show_avatars.is_some()
    };
    let (Some(_), Some(notifications), Some(display)) =
        (&config.theme, &config.notifications, &config.display)
    else {
        return Err(OperationError::InvalidData);
    };
    if !complete(notifications, display) {
        return Err(OperationError::InvalidData);
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    //! The merge of one switch over a read-back configuration.

    use super::*;

    fn saved() -> UserConfig {
        UserConfig {
            theme: Some("dark".into()),
            notifications: Some(Notifications {
                enabled: Some(true),
                message_preview: Some(true),
                sound: Some(false),
                mentions: Some(true),
            }),
            display: Some(Display {
                font_size: Some("huge".into()),
                message_density: Some("compact".into()),
                show_timestamps: Some(false),
                show_avatars: Some(true),
            }),
        }
    }

    #[test]
    fn one_switch_changes_and_every_other_field_is_kept() {
        let config = with_switch(saved(), NotificationSwitch::MessagePreview(false)).unwrap();
        let notifications = config.notifications.unwrap();
        assert_eq!(notifications.message_preview, Some(false));
        assert_eq!(notifications.sound, Some(false));
        assert_eq!(notifications.enabled, Some(true));
        assert_eq!(config.theme.as_deref(), Some("dark"));
        let display = config.display.unwrap();
        assert_eq!(display.font_size.as_deref(), Some("huge"));
        assert_eq!(display.show_timestamps, Some(false));
    }

    #[test]
    fn a_read_back_that_leaves_a_field_out_is_refused() {
        let mut no_sound = saved();
        no_sound.notifications.as_mut().unwrap().sound = None;
        assert!(matches!(
            with_switch(no_sound, NotificationSwitch::Enabled(false)),
            Err(OperationError::InvalidData)
        ));
        let mut no_display = saved();
        no_display.display = None;
        assert!(matches!(
            with_switch(no_display, NotificationSwitch::Sound(true)),
            Err(OperationError::InvalidData)
        ));
        let mut no_theme = saved();
        no_theme.theme = None;
        assert!(with_switch(no_theme, NotificationSwitch::Sound(true)).is_err());
    }

    #[test]
    fn display_changes_preserve_every_notification_and_reject_missing_evidence() {
        let changed = with_display(saved(), DisplayChange::ShowAvatars(false)).unwrap();
        assert_eq!(changed.theme.as_deref(), Some("dark"));
        let notifications = changed.notifications.unwrap();
        assert_eq!(notifications.enabled, Some(true));
        assert_eq!(notifications.mentions, Some(true));
        assert_eq!(notifications.message_preview, Some(true));
        assert_eq!(notifications.sound, Some(false));
        let display = changed.display.unwrap();
        assert_eq!(display.show_avatars, Some(false));
        assert_eq!(display.show_timestamps, Some(false));
        assert_eq!(display.font_size.as_deref(), Some("huge"));
        assert_eq!(display.message_density.as_deref(), Some("compact"));
        let mut missing = saved();
        missing.notifications.as_mut().unwrap().sound = None;
        assert!(matches!(
            with_display(missing, DisplayChange::FontSize("small".into())),
            Err(OperationError::InvalidData)
        ));
    }
}
