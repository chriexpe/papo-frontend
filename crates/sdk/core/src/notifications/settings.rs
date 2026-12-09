//! Durable device notification settings and atomic channel-mute changes; backend switches stay separate.

use super::{ChannelNotificationMode, NotificationError, NotificationService, expiry, ledger};
use crate::{Session, UnixMicros, Uuid};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Device-local suppression for one channel in one account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ChannelMute {
    /// Remains effective until explicitly removed or replaced.
    Indefinite,
    /// Effective strictly before this absolute UTC deadline, in Unix microseconds.
    Until {
        /// Expiry in microseconds since the Unix epoch, independent of local time zones.
        expires_at_us: i64,
    },
}

impl ChannelMute {
    /// Evaluates committed suppression at the supplied wall-clock instant.
    #[must_use]
    pub const fn is_effective(self, now: UnixMicros) -> bool {
        match self {
            Self::Indefinite => true,
            Self::Until { expires_at_us } => now.0 < expires_at_us,
        }
    }
}

/// Durable device policy, isolated per authenticated account.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent device notification switches"
)]
pub struct NotificationSettings {
    /// Master device-account switch.
    pub enabled: bool,
    /// Permit mention/reply triggers.
    pub mentions: bool,
    /// Permit direct-conversation alerts.
    pub direct_messages: bool,
    /// Permit preview bytes in platform handoffs; default false for lock-screen privacy.
    pub preview: bool,
    /// Permit sound.
    pub sound: bool,
    /// Device-local channel suppression. Historical persisted ID sets decode as indefinite mutes.
    #[serde(deserialize_with = "read_mutes")]
    pub muted: BTreeMap<Uuid, ChannelMute>,
    /// Device-specific channel overrides; backend off cannot be overridden.
    pub channels: BTreeMap<Uuid, ChannelNotificationMode>,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            mentions: true,
            direct_messages: true,
            preview: false,
            sound: true,
            muted: BTreeMap::new(),
            channels: BTreeMap::new(),
        }
    }
}

fn read_mutes<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<Uuid, ChannelMute>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StoredMutes {
        Current(BTreeMap<Uuid, ChannelMute>),
        Historical(BTreeSet<Uuid>),
    }
    Ok(match StoredMutes::deserialize(deserializer)? {
        StoredMutes::Current(mutes) => mutes,
        StoredMutes::Historical(channels) => channels
            .into_iter()
            .map(|channel| (channel, ChannelMute::Indefinite))
            .collect(),
    })
}

impl NotificationSettings {
    /// Evaluates the stored mute at an instant; this does not override backend policy.
    #[must_use]
    pub fn is_muted(&self, channel: Uuid, now: UnixMicros) -> bool {
        self.muted
            .get(&channel)
            .is_some_and(|mute| mute.is_effective(now))
    }

    pub(super) fn remove_expired(&mut self, now: UnixMicros) -> bool {
        let before = self.muted.len();
        self.muted.retain(|_, mute| mute.is_effective(now));
        self.muted.len() != before
    }

    pub(super) fn next_expiry(&self) -> Option<i64> {
        self.muted
            .values()
            .filter_map(|mute| match mute {
                ChannelMute::Until { expires_at_us } => Some(*expires_at_us),
                ChannelMute::Indefinite => None,
            })
            .min()
    }
}

/// Loads under the existing policy serializer and retires elapsed entries with FULL durability.
/// A stale timer never edits an earlier image or removes a concurrently extended mute.
pub(super) async fn current(session: &Session) -> Result<NotificationSettings, NotificationError> {
    let _serial = session.inner.notifications.serial.lock().await;
    let mut settings = ledger::settings(session).await?;
    if settings.remove_expired(expiry::now(session)?) {
        ledger::save_settings(session, settings.clone()).await?;
    }
    Ok(settings)
}

impl NotificationService {
    /// Loads device policy and durably retires expired mutes. Backend settings remain separate.
    /// Expiry uses the injected wall clock: before retirement, moving it backwards can extend a
    /// mute; after the FULL retirement commit, a clock correction cannot resurrect that mute.
    ///
    /// # Errors
    /// Returns corrupt state, an invalid clock, revoked account or durable storage failure.
    pub async fn settings(&self) -> Result<NotificationSettings, NotificationError> {
        expiry::start(&self.session);
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move { Ok(current(&session).await) })
            .await?
    }

    /// Replaces device policy with FULL durability; already expired entries are removed.
    /// All notification producers and badges use these same committed settings and deadlines.
    ///
    /// # Errors
    /// Returns revoked account, an invalid clock or durable storage failure.
    pub async fn set_settings(
        &self,
        settings: NotificationSettings,
    ) -> Result<(), NotificationError> {
        expiry::start(&self.session);
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move { Ok(replace(&session, settings).await) })
            .await?
    }

    /// Atomically replaces one channel mute, or explicitly unmutes it with `None`.
    /// Other settings are preserved. A deadline at or before the current clock means unmute.
    /// The account comes from this exact capability; no current-account lookup is involved.
    ///
    /// # Errors
    /// Returns revoked account, an invalid clock, corrupt settings or durable storage failure.
    pub async fn set_channel_mute(
        &self,
        channel: Uuid,
        mute: Option<ChannelMute>,
    ) -> Result<(), NotificationError> {
        expiry::start(&self.session);
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move { Ok(change_mute(&session, channel, mute).await) })
            .await?
    }
}

async fn replace(
    session: &Session,
    mut settings: NotificationSettings,
) -> Result<(), NotificationError> {
    let _serial = session.inner.notifications.serial.lock().await;
    settings.remove_expired(expiry::now(session)?);
    ledger::save_settings(session, settings).await
}

async fn change_mute(
    session: &Session,
    channel: Uuid,
    mute: Option<ChannelMute>,
) -> Result<(), NotificationError> {
    let _serial = session.inner.notifications.serial.lock().await;
    let mut settings = ledger::settings(session).await?;
    match mute {
        Some(mute) => {
            settings.muted.insert(channel, mute);
        }
        None => {
            settings.muted.remove(&channel);
        }
    }
    settings.remove_expired(expiry::now(session)?);
    ledger::save_settings(session, settings).await
}
