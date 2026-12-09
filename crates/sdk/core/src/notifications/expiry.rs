//! One account-scoped deadline worker retires elapsed mutes; policy still evaluates stored deadlines directly.

use super::{NotificationError, NotificationStatus, settings};
use crate::{Session, UnixMicros};
use std::{
    sync::atomic::Ordering,
    time::{Duration, SystemTime},
};

pub(crate) fn start(session: &Session) {
    if session.is_closed()
        || session
            .inner
            .notifications
            .expiry_started
            .swap(true, Ordering::AcqRel)
    {
        return;
    }
    let session = session.clone();
    let runtime = session.client.inner.runtime.clone();
    let token = session.inner.tasks.token();
    runtime.spawn(async move {
        let _token = token;
        run(&session).await;
    });
}

async fn run(session: &Session) {
    let clock = &session.client.inner.config.clock;
    let mut changes = session.inner.notifications.policy_changes.subscribe();
    loop {
        if session.is_closed() {
            return;
        }
        changes.borrow_and_update();
        let deadline = match settings::current(session).await {
            Ok(settings) => settings.next_expiry().and_then(at),
            Err(_) => {
                if session.is_closed() {
                    return;
                }
                session
                    .inner
                    .notifications
                    .status
                    .send_replace(NotificationStatus::Fault);
                // Time can make a committed deadline ineffective even when retiring its
                // stored row fails. Wake badge evaluation without signaling a FULL commit.
                session.inner.notifications.deadline_changes.send_replace(());
                // A failed expiry commit remains authoritative and is retried at a bounded pace.
                clock.now().checked_add(Duration::from_secs(60))
            }
        };
        tokio::select! { biased;
            () = session.inner.root.cancelled() => return,
            result = changes.changed() => if result.is_err() { return; },
            () = async {
                if let Some(deadline) = deadline {
                    clock.sleep_until(deadline).await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {},
        }
    }
}

pub(crate) fn now(session: &Session) -> Result<UnixMicros, NotificationError> {
    let time = session.client.inner.config.clock.now();
    let micros = match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(duration) => i128::try_from(duration.as_micros()),
        Err(error) => i128::try_from(error.duration().as_micros()).map(|micros| -micros),
    }
    .map_err(|_| NotificationError::InvalidData)?;
    i64::try_from(micros)
        .map(UnixMicros)
        .map_err(|_| NotificationError::InvalidData)
}

fn at(micros: i64) -> Option<SystemTime> {
    let duration = Duration::from_micros(micros.unsigned_abs());
    if micros < 0 {
        SystemTime::UNIX_EPOCH.checked_sub(duration)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(duration)
    }
}
