//! The engine's side of the call's video publications, the camera (`camera.rs`) and the shared
//! screen (`screen.rs`): keeping both in step after each command or negotiation step, the one
//! offer their changes need, ends and failures, and failing a publication the server never
//! announces. Each offer says what it publishes, so the server hears each intent ahead of it
//! (the SDK's `publishing.rs`). What should be open is each publication's; when to look again,
//! the engine's.

use super::Engine;
use crate::{
    graph_events::{OpenedCamera, OpenedScreen},
    negotiation::Negotiation,
    pipeline::MediaResult,
    platform::MediaDevices,
    publication::{Host, Steps},
};
use papo_sdk::{MediaReportKind, Publishing, ScreenTransmission};
use std::{cell::Cell, time::Instant};

impl Engine {
    /// Brings the camera and the screen in step with what is asked of them, then offers once if
    /// either publication changed. One offer introduces at most one new sending line
    /// (`publication.rs`): the camera's goes first, the screen's in the next offer.
    pub(super) async fn update_publications(
        &mut self,
        reports: &mut Vec<MediaReportKind>,
    ) -> MediaResult<()> {
        self.yield_test_camera().await;
        let host = host(
            &self.graph,
            &self.negotiation,
            self.devices.as_ref(),
            &self.seen_csrcs,
        );
        let mut steps = self.camera.reconcile(&host).await;
        let screen = self.screen.reconcile(&host).await;
        steps.reports.extend(screen.reports);
        steps.offer |= screen.offer;
        self.apply(steps, reports).await?;
        self.report_screen_transmission(reports);
        self.fit_video(reports).await
    }

    /// Takes `steps`' reports, and offers if they ask for it.
    pub(super) async fn apply(
        &mut self,
        steps: Steps,
        reports: &mut Vec<MediaReportKind>,
    ) -> MediaResult<()> {
        reports.extend(steps.reports);
        if steps.offer {
            reports.push(self.offer().await?);
        }
        Ok(())
    }

    /// A new local offer, saying what it publishes.
    pub(super) async fn offer(&mut self) -> MediaResult<MediaReportKind> {
        let publishing = Publishing {
            camera: self.camera.published(),
            screen: self.screen.published(),
        };
        self.negotiation.offer(publishing).await
    }

    /// Completes a non-blocking camera device open and reconciles publications if it attached.
    pub(super) async fn camera_opened(
        &mut self,
        opened: OpenedCamera,
    ) -> MediaResult<Vec<MediaReportKind>> {
        let host = host(
            &self.graph,
            &self.negotiation,
            self.devices.as_ref(),
            &self.seen_csrcs,
        );
        let steps = self.camera.finish_open(opened, &host);
        let mut reports = Vec::new();
        self.apply(steps, &mut reports).await?;
        self.update_publications(&mut reports).await?;
        Ok(reports)
    }

    /// Completes a non-blocking screen source open and reconciles publications if it attached.
    pub(super) async fn screen_opened(
        &mut self,
        opened: OpenedScreen,
    ) -> MediaResult<Vec<MediaReportKind>> {
        let host = host(
            &self.graph,
            &self.negotiation,
            self.devices.as_ref(),
            &self.seen_csrcs,
        );
        let steps = self.screen.finish_open(opened, &host);
        let mut reports = Vec::new();
        self.apply(steps, &mut reports).await?;
        self.update_publications(&mut reports).await?;
        Ok(reports)
    }

    /// The isolated camera capture pipeline for `serial` posted a bus error.
    pub(super) async fn camera_capture_failed(
        &mut self,
        serial: u64,
        failure: papo_sdk::CameraFailure,
    ) -> MediaResult<Vec<MediaReportKind>> {
        let mut reports = Vec::new();
        if let Some(steps) = self
            .camera
            .capture_failed(serial, failure, self.negotiable())
        {
            self.apply(steps, &mut reports).await?;
        }
        Ok(reports)
    }

    /// The isolated screen capture pipeline for `serial` posted a bus error.
    pub(super) async fn screen_capture_failed(
        &mut self,
        serial: u64,
        flowed: bool,
    ) -> MediaResult<Vec<MediaReportKind>> {
        let mut reports = Vec::new();
        if let Some(steps) = self
            .screen
            .capture_failed(serial, flowed, self.negotiable())
        {
            self.apply(steps, &mut reports).await?;
            self.report_screen_transmission(&mut reports);
        }
        Ok(reports)
    }

    /// Something the camera owns failed (`error` says why, if it did): attempts bounded in-line
    /// encoder recovery before closing and stopping publication.
    pub(super) async fn camera_failed_source(
        &mut self,
        source: &gstreamer::Object,
        error: Option<&gstreamer::glib::Error>,
    ) -> MediaResult<Vec<MediaReportKind>> {
        let steps = self
            .camera
            .failed_source(&self.graph, source, error, self.negotiable())
            .await;
        let mut reports = Vec::new();
        self.apply(steps, &mut reports).await?;
        Ok(reports)
    }

    /// Something the camera owns failed (`error` says why, if it did): it closes, and its
    /// publication stops.
    pub(super) async fn camera_failed(
        &mut self,
        error: Option<&gstreamer::glib::Error>,
    ) -> MediaResult<Vec<MediaReportKind>> {
        let steps = self.camera.failed(error, self.negotiable());
        let mut reports = Vec::new();
        self.apply(steps, &mut reports).await?;
        Ok(reports)
    }

    /// Something the shared screen owns failed: attempts bounded in-line encoder recovery before
    /// ending the share.
    pub(super) async fn screen_failed(
        &mut self,
        source: &gstreamer::Object,
    ) -> MediaResult<Vec<MediaReportKind>> {
        let steps = self
            .screen
            .failed_source(&self.graph, source, self.negotiable())
            .await;
        let mut reports = Vec::new();
        self.apply(steps, &mut reports).await?;
        self.report_screen_transmission(&mut reports);
        Ok(reports)
    }

    /// The shared screen's capture gave the encoder no frames in time.
    pub(super) async fn screen_stalled(&mut self) -> MediaResult<Vec<MediaReportKind>> {
        let steps = self.screen.unannounced(self.negotiable());
        let mut reports = Vec::new();
        self.apply(steps, &mut reports).await?;
        self.report_screen_transmission(&mut reports);
        Ok(reports)
    }

    /// The source of screen capture `serial` ended: if it is still the current one, so does
    /// the share.
    pub(super) async fn screen_ended(&mut self, serial: u64) -> MediaResult<Vec<MediaReportKind>> {
        let mut reports = Vec::new();
        if let Some(steps) = self.screen.source_ended(serial, self.negotiable()) {
            crate::diagnostics::screen_source_ended();
            self.apply(steps, &mut reports).await?;
            self.report_screen_transmission(&mut reports);
        }
        Ok(reports)
    }

    /// A publication the server still doesn't announce at `now`, past its deadline
    /// (`publication/confirmation.rs`), fails: it is never left on with nobody receiving it.
    pub(super) async fn unannounced(&mut self, now: Instant) -> MediaResult<Vec<MediaReportKind>> {
        let mut reports = Vec::new();
        if self.camera.unannounced_at(now) {
            crate::diagnostics::camera_unannounced();
            reports = self.camera_failed(None).await?;
        }
        if self.screen.unannounced_at(now) {
            crate::diagnostics::screen_unannounced();
            let steps = self.screen.unannounced(self.negotiable());
            self.apply(steps, &mut reports).await?;
            self.report_screen_transmission(&mut reports);
        }
        Ok(reports)
    }

    /// Says whether the shared screen is sent now, when that changed. Suspension is the
    /// send-rate owner's to decide.
    pub(super) fn report_screen_transmission(&mut self, reports: &mut Vec<MediaReportKind>) {
        let now = self.screen.sharing().then(|| {
            if !self.screen.received() {
                ScreenTransmission::Starting
            } else if self.screen.suspended() {
                ScreenTransmission::SuspendedForBandwidth
            } else {
                ScreenTransmission::Sending
            }
        });
        if now != self.screen_transmission {
            self.screen_transmission = now;
            if let Some(transmission) = now {
                reports.push(MediaReportKind::ScreenTransmission {
                    transmission,
                    request: self.screen.request(),
                });
            }
        }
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
        negotiable(&self.negotiation)
    }
}

/// Where publications open now: the graph, the peer, and whether an offer is allowed. A host
/// lasts one reconcile, and so does its one introduction. (Fields, not the engine: the
/// publications reconciled are the engine's too.)
pub(super) fn host<'a>(
    graph: &'a gstreamer::Pipeline,
    negotiation: &'a Negotiation,
    devices: &'a dyn MediaDevices,
    avoid_ssrcs: &'a [u32],
) -> Host<'a> {
    Host {
        graph,
        peer: &negotiation.webrtc,
        devices,
        negotiated: negotiable(negotiation),
        introduction: Cell::new(true),
        avoid_ssrcs,
    }
}

fn negotiable(negotiation: &Negotiation) -> bool {
    negotiation.established() && !negotiation.waiting()
}
