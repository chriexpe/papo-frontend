//! The engine's side of the call's camera (`camera.rs`): keeping it in step after each command
//! or negotiation step, the offer a change of its publication needs, and failing a publication
//! the server never announces. What should be open is
//! the camera's; when to look again, the engine's.

use super::Engine;
use crate::{camera::Host, pipeline::MediaResult};
use papo_sdk::MediaReportKind;

impl Engine {
    /// Brings the camera in step with what is asked of it, then offers if its publication changed.
    pub(super) async fn update_camera(
        &mut self,
        reports: &mut Vec<MediaReportKind>,
    ) -> MediaResult<()> {
        self.yield_test_camera().await;
        let host = Host {
            graph: &self.graph,
            peer: &self.negotiation.webrtc,
            devices: self.devices.as_ref(),
            negotiated: self.negotiable(),
        };
        let steps = self.camera.reconcile(&host).await;
        reports.extend(steps.reports);
        if steps.offer {
            reports.push(self.negotiation.offer().await?);
        }
        self.fit_camera(reports).await
    }

    /// Something the camera owns failed (`error` says why, if it did): it closes, and its publication
    /// stops.
    pub(super) async fn camera_failed(
        &mut self,
        error: Option<&gstreamer::glib::Error>,
    ) -> MediaResult<Vec<MediaReportKind>> {
        let negotiated = self.negotiable();
        let steps = self.camera.failed(error, negotiated);
        let mut reports = steps.reports;
        if steps.offer {
            reports.push(self.negotiation.offer().await?);
        }
        Ok(reports)
    }

    /// A publication the server still doesn't announce at `now`, past its deadline
    /// (`camera/confirmation.rs`), fails the camera: it is never left on with nobody receiving it.
    pub(super) async fn camera_unannounced(
        &mut self,
        now: std::time::Instant,
    ) -> MediaResult<Vec<MediaReportKind>> {
        if !self.camera.unannounced_at(now) {
            return Ok(Vec::new());
        }
        crate::diagnostics::camera_unannounced();
        self.camera_failed(None).await
    }

    /// Tells the device tests whether this call wants its camera, and before it opens it lets a
    /// Test camera's own capture go first, `TEST_YIELD` at most: a camera open twice reads as
    /// busy.
    async fn yield_test_camera(&self) {
        let Some(line) = &self.test_line else {
            return;
        };
        line.camera_wanted(self.camera.wanted());
        if !self.camera.will_open() {
            return;
        }
        let until = tokio::time::Instant::now() + super::TEST_YIELD;
        while line.test_holds_camera() && tokio::time::Instant::now() < until {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    /// Whether an offer can be made now: the first answer arrived and none is awaited.
    pub(super) fn negotiable(&self) -> bool {
        self.negotiation.established() && !self.negotiation.waiting()
    }
}
