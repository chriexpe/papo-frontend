//! The calendar clock the SDK schedules credential deadlines by; what is scheduled belongs
//! to its callers.
//!
//! Tokio's clock is monotonic and, on Linux, stands still while the machine is suspended,
//! so a deadline set in wall time (a session token's `exp`) cannot be awaited with a
//! single Tokio sleep: after a resume it would fire late by the whole suspension.

use std::{
    future::Future,
    pin::Pin,
    time::{Duration, SystemTime},
};

/// The longest single Tokio sleep [`SystemClock`] takes before reading the wall clock
/// again: how late a deadline can be noticed after a resume or a clock change.
const LONGEST_NAP: Duration = Duration::from_secs(60);

/// A future that resolves at a wall-clock time.
pub type WallSleep<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

/// The wall clock the SDK reads and sleeps on. Tests inject a controlled one.
pub trait WallClock: Send + Sync {
    /// The current wall-clock time.
    fn now(&self) -> SystemTime;

    /// Resolves once `now()` has reached `at`, at most about a minute late in production.
    /// Already reached: resolves at once.
    fn sleep_until(&self, at: SystemTime) -> WallSleep<'_>;
}

/// The system's wall clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl WallClock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    fn sleep_until(&self, at: SystemTime) -> WallSleep<'_> {
        Box::pin(async move {
            // Nap in slices: a suspended machine's Tokio clock stops, its wall clock does not.
            while let Ok(remaining) = at.duration_since(SystemTime::now())
                && !remaining.is_zero()
            {
                tokio::time::sleep(remaining.min(LONGEST_NAP)).await;
            }
        })
    }
}
