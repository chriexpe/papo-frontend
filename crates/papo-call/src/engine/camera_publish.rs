//! The engine's side of the call's camera (`camera.rs`): keeping it in step after each command
//! or negotiation step, and the offer a change of its publication needs. What should be open is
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

    /// Whether an offer can be made now: the first answer arrived and none is awaited.
    pub(super) fn negotiable(&self) -> bool {
        self.negotiation.established() && !self.negotiation.waiting()
    }
}
