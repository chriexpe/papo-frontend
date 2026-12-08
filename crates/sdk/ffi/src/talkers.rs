//! Direct shared Talkers adapter. Rust monotonic instants become redraw delays, never wall clocks.
use crate::{
    call_view::{FfiActiveCallView, FfiVoiceRoomView},
    error::FfiError,
    identity::parse_uuid,
};
use papo_sdk_ui as ui;
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

pub(crate) fn delay_ms(due: Option<Instant>, now: Instant) -> Option<u64> {
    due.map(|due| u64::try_from(due.saturating_duration_since(now).as_millis()).unwrap_or(u64::MAX))
}
/// Shared visible-ring/recent-speaker result and when it next changes without server traffic.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiTalkerView {
    /// Backend person UUIDs whose speaking rings are currently visible.
    pub ringed: Vec<String>,
    /// Backend person UUIDs retained by the shared recent-speaker policy.
    pub recent: Vec<String>,
    /// Monotonic redraw delay until the next ring change, in milliseconds.
    pub next_ring_change_ms: Option<u64>,
    /// Monotonic redraw delay until any shared recent-speaker state changes.
    pub next_change_ms: Option<u64>,
}
fn view(native: &ui::Talkers, now: Instant) -> FfiTalkerView {
    FfiTalkerView {
        ringed: native
            .ringed(now)
            .into_iter()
            .map(|id| id.to_string())
            .collect(),
        recent: native
            .recent(now)
            .into_iter()
            .map(|id| id.to_string())
            .collect(),
        next_ring_change_ms: delay_ms(native.next_ring_change(now), now),
        next_change_ms: delay_ms(native.next_change(now), now),
    }
}
/// Speaking age uses this process's monotonic clock.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiSpoke {
    /// No speaking evidence exists for this person in the followed call or room.
    Never,
    /// The person most recently stopped speaking.
    Stopped {
        /// Elapsed monotonic milliseconds since the stop transition.
        age_ms: u64,
    },
    /// The person is currently speaking.
    Talking {
        /// Elapsed monotonic milliseconds since the speaking transition.
        age_ms: u64,
    },
}
/// One shared presentation history, reset by the SDK helper when its call/room changes.
#[derive(uniffi::Object)]
pub struct FfiTalkers {
    pub(crate) inner: Mutex<ui::Talkers>,
}
#[uniffi::export]
impl FfiTalkers {
    /// Creates an independent shared speaking-history reducer for one native presentation.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(ui::Talkers::new()),
        })
    }
    /// Applies exact active-call facts to the shared speaking and recent-speaker reducer.
    pub fn observe_active(&self, active: &Arc<FfiActiveCallView>) -> FfiTalkerView {
        let now = Instant::now();
        let mut native = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        native.observe(&active.inner, now);
        view(&native, now)
    }
    /// Applies exact voice-room facts; the shared reducer resets when the followed room changes.
    pub fn observe_room(&self, room: &Arc<FfiVoiceRoomView>) -> FfiTalkerView {
        let now = Instant::now();
        let mut native = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        native.observe_room(&room.inner, now);
        view(&native, now)
    }
    /// Computes the current monotonic presentation, including updated redraw delays.
    pub fn snapshot(&self) -> FfiTalkerView {
        let native = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        view(&native, Instant::now())
    }
    /// Returns the shared speaking state and elapsed age for one person.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the person identifier is not a UUID.
    pub fn spoke(&self, user_id: &str) -> Result<FfiSpoke, FfiError> {
        let user = parse_uuid(user_id)?;
        let native = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        let age = |since: Instant| {
            u64::try_from(now.saturating_duration_since(since).as_millis()).unwrap_or(u64::MAX)
        };
        Ok(match native.spoke(user) {
            ui::Spoke::Never => FfiSpoke::Never,
            ui::Spoke::Stopped(since) => FfiSpoke::Stopped { age_ms: age(since) },
            ui::Spoke::Talking(since) => FfiSpoke::Talking { age_ms: age(since) },
        })
    }
    /// Returns the person's zero-based arrival position, or absence when they are not present.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the person identifier is not a UUID.
    pub fn arrival(&self, user_id: &str) -> Result<Option<u64>, FfiError> {
        Ok(self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .arrival(parse_uuid(user_id)?)
            .map(|at| at as u64))
    }
}
