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

/// Stable shared identity for a person's camera or screen-share tile.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiTileKey {
    /// Exact backend person UUID.
    pub user_id: String,
    /// Camera or screen-share stream identity.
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
/// Shared featured/spotlit selection restricted to the native view's current stage.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSpotlightView {
    /// Picture selected by shared manual, screen-share and speaker precedence.
    pub featured: Option<FfiTileKey>,
    /// Current explicitly selected tile, when it remains on stage.
    pub by_hand: Option<FfiTileKey>,
    /// Current manual or screen-share spotlight, when it remains on stage.
    pub spotlit: Option<FfiTileKey>,
    /// Whether showing everyone was the latest explicit layout choice.
    pub everyone_chosen: bool,
}
/// Shared spotlight reducer; native UI supplies facts and explicit layout actions.
#[derive(uniffi::Object)]
pub struct FfiSpotlight {
    inner: Mutex<ui::Spotlight>,
}
#[uniffi::export]
impl FfiSpotlight {
    /// Creates an independent shared spotlight reducer for one call presentation.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(ui::Spotlight::default()),
        })
    }
    /// Returns the next monotonic hold deadline as a redraw delay; the SDK schedules no UI task.
    pub fn observe(
        &self,
        active: &Option<Arc<FfiActiveCallView>>,
        talkers: &Arc<FfiTalkers>,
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
    /// Resolves the current shared layout selection among the supplied visible stage tiles.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if any tile's person identifier is malformed.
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
    /// Applies the shared tile-press rule: select this tile or restore everyone if already spotlit.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the pressed or stage tile has a malformed person UUID.
    pub fn pressed(&self, tile: FfiTileKey, on_stage: Vec<FfiTileKey>) -> Result<(), FfiError> {
        let tile = tile.try_into()?;
        let on_stage = tiles(on_stage)?;
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pressed(tile, &on_stage);
        Ok(())
    }
    /// Applies an explicit native choice to spotlight this exact tile.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the tile's person identifier is malformed.
    pub fn spotlight(&self, tile: FfiTileKey) -> Result<(), FfiError> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .spotlight(tile.try_into()?);
        Ok(())
    }
    /// Restores the shared grid choice and puts existing screen-share spotlights back.
    pub fn everyone(&self) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .everyone();
    }
    /// Applies a native spotlight-layout choice so the shared featured picture takes the stage.
    pub fn feature_again(&self) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .feature_again();
    }
}
