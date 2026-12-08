//! Shared stable call-slot placement; clients supply only available places and presentation keys.
use crate::{
    error::FfiError,
    identity::parse_uuid,
    talkers::{FfiTalkers, delay_ms},
};
use papo_sdk_ui as ui;
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Clone, Copy, Debug, uniffi::Enum)]
/// The presentation role of a contender in shared call-slot placement.
pub enum FfiSlotKind {
    /// A generic participant place without camera or speaking preference.
    Anyone,
    /// A participant voice place ranked using shared talker state.
    Voice,
    /// A participant camera place.
    Camera,
    /// A participant screen-share place.
    Share,
}
impl From<FfiSlotKind> for ui::SlotKind {
    fn from(v: FfiSlotKind) -> Self {
        match v {
            FfiSlotKind::Anyone => Self::Anyone,
            FfiSlotKind::Voice => Self::Voice,
            FfiSlotKind::Camera => Self::Camera,
            FfiSlotKind::Share => Self::Share,
        }
    }
}
/// A host presentation key is a layout identity only, never a native capability or pointer.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSlotContender {
    /// Stable host layout identity; it is not a native handle.
    pub key: u64,
    /// Participant UUID whose shared speaking state informs placement.
    pub user_id: String,
    /// The type of place this contender would occupy.
    pub kind: FfiSlotKind,
    /// Whether this contender represents the local participant.
    pub yours: bool,
}
#[derive(Clone, Debug, uniffi::Record)]
/// Shared placement result plus the next time-based reconsideration deadline.
pub struct FfiPlaced {
    /// Selected layout identities in display order.
    pub keys: Vec<u64>,
    /// Delay in milliseconds until the placement may change without a new input event.
    pub next_change_ms: Option<u64>,
}
#[derive(Clone, Copy, Debug, uniffi::Enum)]
/// How the shared talker policy currently retains a voice place.
pub enum FfiVoiceHold {
    /// The participant is currently speaking.
    Talking,
    /// The participant is retained for the remaining shared hold interval.
    Until {
        /// Milliseconds remaining in the hold, measured from this query.
        remaining_ms: u64,
    },
    /// No speaking or recent-speaking hold remains.
    Gone,
}
#[derive(uniffi::Object)]
/// One shared stable placement owner for a call presentation surface.
pub struct FfiCallSlots {
    inner: Mutex<ui::CallSlots<u64>>,
}
#[uniffi::export]
impl FfiCallSlots {
    #[uniffi::constructor]
    /// Create an empty placement history for one presentation owner.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(ui::CallSlots::new()),
        })
    }
    /// Place contenders into the available number of slots using the shared talker policy.
    ///
    /// # Errors
    /// Returns invalid input when a participant UUID cannot be parsed; placement policy remains
    /// in the shared UI crate.
    pub fn place(
        &self,
        contenders: Vec<FfiSlotContender>,
        room: u32,
        talkers: &Arc<FfiTalkers>,
    ) -> Result<FfiPlaced, FfiError> {
        let contenders = contenders
            .into_iter()
            .map(|v| {
                Ok(ui::Contender {
                    key: v.key,
                    user: parse_uuid(&v.user_id)?,
                    kind: v.kind.into(),
                    yours: v.yours,
                })
            })
            .collect::<Result<Vec<_>, FfiError>>()?;
        let talkers = talkers
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut native = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        let placed = native.place(&contenders, room as usize, &talkers, now);
        Ok(FfiPlaced {
            keys: placed.keys,
            next_change_ms: delay_ms(placed.next_change, now),
        })
    }
    /// Whether the last placement still owns the supplied layout identity.
    #[must_use]
    pub fn holds(&self, key: u64) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .holds(key)
    }
    /// Transfer an existing layout place to its replacement identity without re-ranking all
    /// contenders.
    pub fn hand_over(&self, from: u64, to: u64) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .hand_over(from, to);
    }
    /// Read the shared speaking hold for a participant at the current monotonic instant.
    ///
    /// # Errors
    /// Returns invalid input when the participant UUID cannot be parsed.
    pub fn voice_hold(
        &self,
        talkers: &Arc<FfiTalkers>,
        user_id: &str,
    ) -> Result<FfiVoiceHold, FfiError> {
        let user = parse_uuid(user_id)?;
        let native = talkers
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        Ok(match ui::voice_hold(&native, user, now) {
            ui::VoiceHold::Talking => FfiVoiceHold::Talking,
            ui::VoiceHold::Gone => FfiVoiceHold::Gone,
            ui::VoiceHold::Until(until) => FfiVoiceHold::Until {
                remaining_ms: delay_ms(Some(until), now).unwrap_or(0),
            },
        })
    }
}
