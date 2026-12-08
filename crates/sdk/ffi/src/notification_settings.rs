//! Device/account notification policy translation; evaluation and persistence remain in the SDK.

use crate::{identity::parse_uuid, notification_error::FfiNotificationError};
use papo_sdk_ui::sdk;
use std::collections::{BTreeMap, BTreeSet};

/// Per-channel device override; a backend denial always still wins.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiChannelNotificationMode {
    /// No device notifications for this channel.
    Off,
    /// Shared mention/reply/direct-message policy.
    Mentions,
    /// Every policy-eligible message.
    All,
}

impl From<sdk::ChannelNotificationMode> for FfiChannelNotificationMode {
    fn from(value: sdk::ChannelNotificationMode) -> Self {
        match value {
            sdk::ChannelNotificationMode::Off => Self::Off,
            sdk::ChannelNotificationMode::Mentions => Self::Mentions,
            sdk::ChannelNotificationMode::All => Self::All,
        }
    }
}

impl From<FfiChannelNotificationMode> for sdk::ChannelNotificationMode {
    fn from(value: FfiChannelNotificationMode) -> Self {
        match value {
            FfiChannelNotificationMode::Off => Self::Off,
            FfiChannelNotificationMode::Mentions => Self::Mentions,
            FfiChannelNotificationMode::All => Self::All,
        }
    }
}

/// One device-specific channel policy entry.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelNotificationSetting {
    /// Backend channel identity.
    pub channel_id: String,
    /// Device policy only, never independent authorization.
    pub mode: FfiChannelNotificationMode,
}

/// Durable account-local device policy, committed by the SDK with FULL durability.
#[derive(Clone, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent SDK policy switches preserve their own combinations across the ABI"
)]
pub struct FfiNotificationSettings {
    /// Device-account master switch.
    pub enabled: bool,
    /// Permit shared mention/reply triggers.
    pub mentions: bool,
    /// Permit direct-conversation alerts.
    pub direct_messages: bool,
    /// Permit content bytes in platform handoffs.
    pub preview: bool,
    /// Permit sound.
    pub sound: bool,
    /// Muted backend channels.
    pub muted_channels: Vec<String>,
    /// Channel-specific overrides, ordered by backend identity.
    pub channels: Vec<FfiChannelNotificationSetting>,
}

impl From<sdk::NotificationSettings> for FfiNotificationSettings {
    fn from(value: sdk::NotificationSettings) -> Self {
        Self {
            enabled: value.enabled,
            mentions: value.mentions,
            direct_messages: value.direct_messages,
            preview: value.preview,
            sound: value.sound,
            muted_channels: value.muted.iter().map(ToString::to_string).collect(),
            channels: value
                .channels
                .into_iter()
                .map(|(channel, mode)| FfiChannelNotificationSetting {
                    channel_id: channel.to_string(),
                    mode: mode.into(),
                })
                .collect(),
        }
    }
}

impl TryFrom<FfiNotificationSettings> for sdk::NotificationSettings {
    type Error = FfiNotificationError;

    fn try_from(value: FfiNotificationSettings) -> Result<Self, Self::Error> {
        let muted = value
            .muted_channels
            .iter()
            .map(|id| parse_uuid(id))
            .collect::<Result<BTreeSet<_>, _>>()
            .map_err(|_| FfiNotificationError::InvalidData)?;
        let mut channels = BTreeMap::new();
        for setting in value.channels {
            let channel =
                parse_uuid(&setting.channel_id).map_err(|_| FfiNotificationError::InvalidData)?;
            if channels.insert(channel, setting.mode.into()).is_some() {
                return Err(FfiNotificationError::InvalidData);
            }
        }
        Ok(Self {
            enabled: value.enabled,
            mentions: value.mentions,
            direct_messages: value.direct_messages,
            preview: value.preview,
            sound: value.sound,
            muted,
            channels,
        })
    }
}

/// Backend-confirmed account switches, distinct from this device's local preferences.
#[derive(Clone, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "These are independent backend-confirmed switches, not mutually exclusive states"
)]
pub struct FfiAccountNotifications {
    /// Backend master switch.
    pub enabled: bool,
    /// Backend mention/reply switch.
    pub mentions: bool,
    /// Backend preview switch.
    pub message_preview: bool,
    /// Backend sound switch.
    pub sound: bool,
}

impl From<sdk::AccountNotifications> for FfiAccountNotifications {
    fn from(value: sdk::AccountNotifications) -> Self {
        Self {
            enabled: value.enabled,
            mentions: value.mentions,
            message_preview: value.message_preview,
            sound: value.sound,
        }
    }
}

/// Unknown account policy is distinct from a closed observation and from disabled notifications.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAccountNotificationEvent {
    /// The current generation has not verified account switches.
    Unknown,
    /// Current confirmed account switches.
    Known {
        /// Backend-confirmed switches.
        settings: FfiAccountNotifications,
    },
}

impl From<Option<sdk::AccountNotifications>> for FfiAccountNotificationEvent {
    fn from(value: Option<sdk::AccountNotifications>) -> Self {
        value.map_or(Self::Unknown, |settings| Self::Known {
            settings: settings.into(),
        })
    }
}
