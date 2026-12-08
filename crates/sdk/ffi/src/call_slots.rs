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
pub enum FfiSlotKind {
    Anyone,
    Voice,
    Camera,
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
    pub key: u64,
    pub user_id: String,
    pub kind: FfiSlotKind,
    pub yours: bool,
}
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPlaced {
    pub keys: Vec<u64>,
    pub next_change_ms: Option<u64>,
}
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiVoiceHold {
    Talking,
    Until { remaining_ms: u64 },
    Gone,
}
#[derive(uniffi::Object)]
pub struct FfiCallSlots {
    inner: Mutex<ui::CallSlots<u64>>,
}
#[uniffi::export]
impl FfiCallSlots {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(ui::CallSlots::new()),
        })
    }
    pub fn place(
        &self,
        contenders: Vec<FfiSlotContender>,
        room: u32,
        talkers: Arc<FfiTalkers>,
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
    pub fn holds(&self, key: u64) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .holds(key)
    }
    pub fn hand_over(&self, from: u64, to: u64) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .hand_over(from, to);
    }
    pub fn voice_hold(
        &self,
        talkers: Arc<FfiTalkers>,
        user_id: String,
    ) -> Result<FfiVoiceHold, FfiError> {
        let user = parse_uuid(&user_id)?;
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
