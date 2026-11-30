//! Publishing the camera once negotiation allows: opening it, checking it sends, and the offer
//! that adds or removes its line. When to publish is the engine's settings; what the camera
//! branch is, `camera.rs`'s.

use super::Engine;
use crate::{negotiation::wait_for_rtp, pipeline::MediaResult};
use papo_sdk::{CaptureState, MediaFatalError, MediaReportKind, MediaWarning};

impl Engine {
    pub(super) async fn update_camera(
        &mut self,
        reports: &mut Vec<MediaReportKind>,
    ) -> MediaResult<()> {
        if !self.negotiation.established() || self.negotiation.waiting() {
            return Ok(());
        }
        if !self.camera_pending && self.camera.publishing() == self.settings.camera_on {
            return Ok(());
        }
        self.camera_pending = false;
        let codec = self.codec.ok_or(MediaFatalError::Internal)?;
        let (state, update) = self.camera.set(
            &self.graph,
            &self.negotiation.webrtc,
            codec,
            self.settings.camera_on.then_some(self.devices.as_ref()),
            self.settings.camera_facing,
        );
        if update
            && state == CaptureState::Active
            && let Some(pad) = self.camera.rtp()
            && wait_for_rtp(pad).await.is_err()
        {
            // The capture device or encoder can fail after accepting Playing.
            // The unoffered line can stay inactive while audio continues.
            self.camera.set(
                &self.graph,
                &self.negotiation.webrtc,
                codec,
                None,
                self.settings.camera_facing,
            );
            reports.push(MediaReportKind::CameraCapture(CaptureState::Unavailable));
            reports.push(MediaReportKind::Warning(MediaWarning::CameraUnavailable));
            return Ok(());
        }
        reports.push(MediaReportKind::CameraCapture(state));
        if state == CaptureState::Unavailable {
            reports.push(MediaReportKind::Warning(MediaWarning::CameraUnavailable));
        }
        if update {
            reports.push(self.negotiation.offer().await?);
        }
        Ok(())
    }
}
