//! Coalesced device-settings observation over the existing commit signal; no second policy image or timer.

use super::{NotificationError, NotificationService, NotificationSettings, expiry};
use crate::ClientError;
use tokio::sync::watch;

/// An initial committed device-policy image followed by coalesced changes, including mute expiry.
/// Dropping it releases the observation. Account revocation terminates pulls with `Closed`.
pub struct NotificationSettingsSubscription {
    service: NotificationService,
    changes: watch::Receiver<()>,
    initial: bool,
}

impl NotificationService {
    /// Observes the current account's device settings with no per-observer worker or message queue.
    /// Expiry wakes the same commit signal used by badges. Backend switches have their own watch.
    /// Deadline wakeup follows [`crate::WallClock::sleep_until`]; delivery evaluates the clock
    /// directly even before a sleeping observer is woken after suspension or a clock change.
    #[must_use]
    pub fn subscribe_settings(&self) -> NotificationSettingsSubscription {
        let changes = self.session.inner.notifications.policy_changes.subscribe();
        expiry::start(&self.session);
        NotificationSettingsSubscription {
            service: self.clone(),
            changes,
            initial: true,
        }
    }
}

impl NotificationSettingsSubscription {
    /// Loads the latest committed image; intermediate updates may coalesce.
    ///
    /// # Errors
    /// Returns revoked ownership, malformed state, clock or durable storage failure.
    pub async fn next(&mut self) -> Result<NotificationSettings, NotificationError> {
        if !self.initial {
            tokio::select! { biased;
                () = self.service.session.inner.root.cancelled() => return Err(ClientError::Closed.into()),
                result = self.changes.changed() => result.map_err(|_| ClientError::Closed)?,
            }
        }
        self.initial = false;
        self.changes.borrow_and_update();
        self.service.settings().await
    }
}
