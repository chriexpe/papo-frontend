//! Shared screen-share and active-speaker spotlight policy; native views supply all call facts.
use crate::{
    call_video::FfiVideoKind,
    call_view::FfiActiveCallView,
    error::FfiError,
    identity::parse_uuid,
    talkers::{FfiTalkers, delay_ms},
};
use papo_sdk_ui as ui;
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiTileKey {
    pub user_id: String,
    pub kind: FfiVideoKind,
}
impl TryFrom<FfiTileKey> for ui::TileKey {
    type Error = FfiError;
    fn try_from(v: FfiTileKey) -> Result<Self, Self::Error> {
        Ok(Self {
            user: parse_uuid(&v.user_id)?,
            kind: v.kind.into(),
        })
    }
}
impl From<ui::TileKey> for FfiTileKey {
    fn from(v: ui::TileKey) -> Self {
        Self {
            user_id: v.user.to_string(),
            kind: v.kind.into(),
        }
    }
}
fn tiles(values: Vec<FfiTileKey>) -> Result<Vec<ui::TileKey>, FfiError> {
    values.into_iter().map(TryInto::try_into).collect()
}
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSpotlightView {
    pub featured: Option<FfiTileKey>,
    pub by_hand: Option<FfiTileKey>,
    pub spotlit: Option<FfiTileKey>,
    pub everyone_chosen: bool,
}
#[derive(uniffi::Object)]
pub struct FfiSpotlight {
    inner: Mutex<ui::Spotlight>,
}
#[uniffi::export]
impl FfiSpotlight {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(ui::Spotlight::default()),
        })
    }
    /// Returns the next monotonic hold deadline as a redraw delay; the SDK schedules no UI task.
    pub fn observe(
        &self,
        active: Option<Arc<FfiActiveCallView>>,
        talkers: Arc<FfiTalkers>,
    ) -> Option<u64> {
        let talkers = talkers
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut native = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        delay_ms(
            native.observe(active.as_ref().map(|v| &v.inner), &talkers, now),
            now,
        )
    }
    pub fn snapshot(&self, on_stage: Vec<FfiTileKey>) -> Result<FfiSpotlightView, FfiError> {
        let on_stage = tiles(on_stage)?;
        let native = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(FfiSpotlightView {
            featured: native.featured(&on_stage).map(Into::into),
            by_hand: native.by_hand(&on_stage).map(Into::into),
            spotlit: native.spotlit(&on_stage).map(Into::into),
            everyone_chosen: native.everyone_chosen(),
        })
    }
    pub fn pressed(&self, tile: FfiTileKey, on_stage: Vec<FfiTileKey>) -> Result<(), FfiError> {
        let tile = tile.try_into()?;
        let on_stage = tiles(on_stage)?;
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pressed(tile, &on_stage);
        Ok(())
    }
    pub fn spotlight(&self, tile: FfiTileKey) -> Result<(), FfiError> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .spotlight(tile.try_into()?);
        Ok(())
    }
    pub fn everyone(&self) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .everyone();
    }
    pub fn feature_again(&self) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .feature_again();
    }
}
