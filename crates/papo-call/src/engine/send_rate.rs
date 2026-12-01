//! The engine's side of the send-rate owner (`send_rate.rs`): fed with each new estimate, each
//! statistics tick and each change to the camera, and its decision applied to the camera. When to
//! ask is the engine's; what to decide is the owner's; how to apply it is the camera's.

use super::Engine;
use crate::{camera::Host, diagnostics, pipeline::MediaResult, send_rate::CameraTarget};
use papo_sdk::{CameraTransmission, MediaReportKind, SendAdaptation};
use std::time::Instant;

impl Engine {
    /// Fits the camera to the budget now.
    pub(super) async fn fit_camera(
        &mut self,
        reports: &mut Vec<MediaReportKind>,
    ) -> MediaResult<()> {
        let now = Instant::now();
        let source = self.camera.sending_source();
        if source != self.rate_source {
            self.send_rate.camera(source);
            self.rate_source = source;
        }
        self.report_transmission(reports);
        let measured = self.camera.encoded_bps(now);
        let Some(target) = self.send_rate.update(now, measured) else {
            self.camera_target = None;
            return Ok(());
        };
        if self
            .camera_target
            .is_none_or(|logged| worth_logging(logged, target))
        {
            diagnostics::camera_target(target, measured);
            self.camera_target = Some(target);
        }
        if !self.camera.apply(target) {
            return Ok(());
        }
        self.report_transmission(reports);
        // Suspended or back: the line's arm comes off or goes on, never an offer.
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
        Ok(())
    }
}

impl Engine {
    /// Says whether the published camera is sent now, when that changed.
    fn report_transmission(&mut self, reports: &mut Vec<MediaReportKind>) {
        let now = self.rate_source.map(|_| {
            if !self.camera.received() {
                CameraTransmission::Starting
            } else if self.camera.suspended() {
                CameraTransmission::SuspendedForBandwidth
            } else {
                CameraTransmission::Sending
            }
        });
        if now != self.transmission {
            self.transmission = now;
            if let Some(transmission) = now {
                reports.push(MediaReportKind::CameraTransmission(transmission));
            }
        }
    }

    /// Says whether the call adapts what it sends, once that is known or changes.
    pub(super) fn report_adaptation(
        &mut self,
        adaptation: SendAdaptation,
        reports: &mut Vec<MediaReportKind>,
    ) {
        if self.adaptation != Some(adaptation) {
            self.adaptation = Some(adaptation);
            reports.push(MediaReportKind::SendAdaptation(adaptation));
        }
        if adaptation == SendAdaptation::Unavailable {
            self.send_rate.fixed();
        }
    }
}

/// A step or suspension changed, or the bitrate moved by more than a tenth since `logged`.
fn worth_logging(logged: CameraTarget, target: CameraTarget) -> bool {
    match (logged, target) {
        (
            CameraTarget::Send {
                size,
                bitrate_bps: before,
            },
            CameraTarget::Send {
                size: now,
                bitrate_bps: after,
            },
        ) => size != now || before.abs_diff(after) > before / 10,
        (logged, target) => logged != target,
    }
}
