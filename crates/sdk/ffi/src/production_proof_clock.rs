//! Feature-gated wall-clock controls for actual generated mute consumers; normal proofs keep system time.

use crate::{error::FfiError, production_proof::FfiProductionProof};
use papo_sdk_ui::sdk::{SystemClock, WallClock, WallSleep};
use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::sync::watch;

pub(super) struct ProofClock(watch::Sender<Option<SystemTime>>);

impl ProofClock {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self(watch::channel(None).0))
    }

    fn freeze(&self) -> Result<i64, FfiError> {
        let mut micros = None;
        self.0.send_modify(|time| {
            let frozen = time.get_or_insert_with(SystemTime::now);
            micros = frozen
                .duration_since(SystemTime::UNIX_EPOCH)
                .ok()
                .and_then(|duration| i64::try_from(duration.as_micros()).ok());
            if let Some(micros) = micros {
                *frozen = SystemTime::UNIX_EPOCH + Duration::from_micros(micros.unsigned_abs());
            }
        });
        micros.ok_or(FfiError::InvalidInput)
    }

    fn advance(&self, micros: u32) -> Result<(), FfiError> {
        if micros == 0 || micros > 60_000_000 {
            return Err(FfiError::InvalidInput);
        }
        let mut changed = false;
        self.0.send_if_modified(|time| {
            if let Some(current) = time
                && let Some(next) = current.checked_add(Duration::from_micros(u64::from(micros)))
            {
                *current = next;
                changed = true;
            }
            changed
        });
        if changed {
            Ok(())
        } else {
            Err(FfiError::InvalidInput)
        }
    }
}

impl WallClock for ProofClock {
    fn now(&self) -> SystemTime {
        self.0.borrow().unwrap_or_else(SystemTime::now)
    }

    fn sleep_until(&self, at: SystemTime) -> WallSleep<'_> {
        let mut changes = self.0.subscribe();
        Box::pin(async move {
            loop {
                let controlled = changes.borrow_and_update().is_some();
                if self.now() >= at {
                    return;
                }
                tokio::select! {
                    result = changes.changed() => if result.is_err() { std::future::pending::<()>().await; },
                    () = async {
                        if controlled { std::future::pending::<()>().await; }
                        else { SystemClock.sleep_until(at).await; }
                    } => {},
                }
            }
        })
    }
}

#[uniffi::export]
impl FfiProductionProof {
    /// Freezes this fixture's injected SDK clock at an exact microsecond; no host clock is changed.
    /// # Errors
    /// Returns closed fixture or an unrepresentable clock value.
    pub fn freeze_notification_clock(&self) -> Result<i64, FfiError> {
        self.client()?;
        self.clock.freeze()
    }

    /// Advances the frozen fixture clock by 1 through 60,000,000 microseconds, waking SDK deadlines.
    /// # Errors
    /// Returns closed fixture, an unfrozen clock or an out-of-bounds step.
    pub fn advance_notification_clock(&self, micros: u32) -> Result<(), FfiError> {
        self.client()?;
        self.clock.advance(micros)
    }
}
