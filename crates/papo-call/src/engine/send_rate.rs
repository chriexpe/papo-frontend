//! The engine's side of the send-rate owner (`send_rate.rs`): fed with each new estimate, each
//! statistics tick and each change to the camera or the shared screen, and its decisions applied
//! to both. When to ask is the engine's; what to decide is the owner's; how to apply it is the
//! camera's and the screen's.

use super::Engine;
use crate::{
    diagnostics,
    pipeline::MediaResult,
    publication::Steps,
    send_rate::{Measured, VideoTarget},
};
use papo_sdk::{CameraTransmission, MediaReportKind, SendAdaptation};
use std::time::Instant;

impl Engine {
    /// Fits what the call sends to the budget now.
    pub(super) async fn fit_video(
        &mut self,
        reports: &mut Vec<MediaReportKind>,
    ) -> MediaResult<()> {
        let now = Instant::now();
        let source = self.camera.sending_source();
        if source != self.rate_source {
            self.send_rate.camera(source);
            self.rate_source = source;
        }
        // A share counts once an offer published it: until then its line sends nothing.
        let screen = self.screen.published();
        if screen != self.rate_screen {
            self.send_rate.screen(screen);
            self.rate_screen = screen;
        }
        self.report_transmission(reports);
        let measured = Measured {
            camera_bps: self.camera.encoded_bps(now),
            screen_bps: self.screen.encoded_bps(now),
        };
        let targets = self.send_rate.decide(now, measured);
        let camera = targets.camera.is_some_and(|target| {
            log_target(
                "camera",
                &mut self.camera_target,
                target,
                measured.camera_bps,
            );
            self.camera.apply(target)
        });
        let screen = targets.screen.is_some_and(|target| {
            log_target(
                "screen",
                &mut self.screen_target,
                target,
                measured.screen_bps,
            );
            self.screen.apply(target)
        });
        if targets.camera.is_none() {
            self.camera_target = None;
        }
        if targets.screen.is_none() {
            self.screen_target = None;
        }
        if !camera && !screen {
            return Ok(());
        }
        // Suspended or back: a line's arm comes off or goes on, never an offer.
        self.report_transmission(reports);
        self.report_screen_transmission(reports);
        let host = super::publications::host(
            &self.graph,
            &self.negotiation,
            self.devices.as_ref(),
            &self.seen_csrcs,
        );
        let mut steps = Steps::default();
        if camera {
            steps = self.camera.reconcile(&host).await;
        }
        if screen {
            let shared = self.screen.reconcile(&host).await;
            steps.reports.extend(shared.reports);
            steps.offer |= shared.offer;
        }
        self.apply(steps, reports).await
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

/// Logs `target` for `what` when it differs enough from what was `logged` last.
fn log_target(
    what: &str,
    logged: &mut Option<VideoTarget>,
    target: VideoTarget,
    encoded_bps: Option<u32>,
) {
    if logged.is_none_or(|logged| worth_logging(logged, target)) {
        diagnostics::video_target(what, target, encoded_bps);
        *logged = Some(target);
    }
}

/// A step or suspension changed, or the bitrate moved by more than a tenth since `logged`.
fn worth_logging(logged: VideoTarget, target: VideoTarget) -> bool {
    match (logged, target) {
        (
            VideoTarget::Send {
                size,
                frames_per_second,
                bitrate_bps: before,
            },
            VideoTarget::Send {
                size: now_size,
                frames_per_second: now_frames,
                bitrate_bps: after,
            },
        ) => {
            size != now_size
                || frames_per_second != now_frames
                || before.abs_diff(after) > before / 10
        }
        (logged, target) => logged != target,
    }
}
