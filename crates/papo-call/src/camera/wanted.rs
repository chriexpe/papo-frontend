//! Whether the call wants its camera, and whether the next reconcile will open the device: what
//! a Test camera running beside the call must know to let the device go first
//! (`engine/camera_publish.rs`, `test_session.rs`).

use super::{Camera, Encoder};

impl Camera {
    /// The next reconcile will open the device: the camera is wanted and nothing holds it back.
    pub fn will_open(&self) -> bool {
        (self.publish || self.preview.is_some())
            && self.capture.is_none()
            && self.opening.is_none()
            && !self.failed
            && matches!(self.encoder, Encoder::Chosen { .. })
    }

    /// The camera is wanted: published or previewed.
    pub fn wanted(&self) -> bool {
        self.publish || self.preview.is_some()
    }
}
