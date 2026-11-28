//! Versioned backend account notification policy; device overrides remain in FULL state.sqlite.
use super::AccountNotifications;
use crate::{ClientError, Generation, session::SessionInner};
use papo_api::wire::{Notifications, WhoamiResponseSettings};

pub(crate) struct BackendPolicy {
    pub generation: Generation,
    version: i64,
    pub config: Notifications,
}
pub(crate) fn remember(
    session: &SessionInner,
    generation: Generation,
    settings: Option<WhoamiResponseSettings>,
) -> Result<(), ClientError> {
    let version = settings
        .as_ref()
        .and_then(|settings| settings.version)
        .unwrap_or(0);
    let config = settings
        .and_then(|settings| settings.config)
        .and_then(|config| config.notifications)
        .unwrap_or_default();
    session.epochs.apply(generation, || {
        let mut cached = session
            .notifications
            .backend
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cached
            .as_ref()
            .is_none_or(|current| current.generation != generation || version >= current.version)
        {
            let changed = cached.as_ref().is_none_or(|current| {
                current.generation != generation
                    || effective_config(&current.config) != effective_config(&config)
            });
            let confirmed = switches(&config);
            *cached = Some(BackendPolicy {
                generation,
                version,
                config,
            });
            drop(cached);
            session.notifications.account.send_if_modified(|current| {
                let changed = *current != Some(confirmed);
                *current = Some(confirmed);
                changed
            });
            if changed {
                session.notifications.policy_changes.send_replace(());
            }
        }
    })?;
    Ok(())
}

fn effective_config(config: &Notifications) -> [bool; 4] {
    let AccountNotifications {
        enabled,
        mentions,
        message_preview,
        sound,
    } = switches(config);
    [enabled, mentions, message_preview, sound]
}

/// The switches as the delivery policy reads them: unstated is on.
fn switches(config: &Notifications) -> AccountNotifications {
    AccountNotifications {
        enabled: config.enabled != Some(false),
        mentions: config.mentions != Some(false),
        message_preview: config.message_preview != Some(false),
        sound: config.sound != Some(false),
    }
}
