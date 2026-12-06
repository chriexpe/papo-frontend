//! The engine's side of the graph's events (`graph_events.rs`): transport changes, latency,
//! tracks arriving and leaving, the first frame of the camera and of the shared screen, the
//! screen's source ending, and failures, by what each means for the call.

use super::Engine;
use crate::{
    graph_events::{Event, recalculate_latency},
    negotiation::ReceiveTrack,
    pipeline::{Branch, MediaResult},
    transport_cc,
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{MediaFatalError, MediaReportKind, MediaTransportState};

impl Engine {
    /// What a graph event means for the call, and the reports it makes.
    pub(super) async fn event(&mut self, event: Event) -> MediaResult<Vec<MediaReportKind>> {
        match event {
            Event::Report(report) => {
                if let MediaReportKind::TransportState(state) = report {
                    self.round_trip.transport(state);
                    self.transport_metrics.transport(state);
                    let (connected, now) = (
                        state == MediaTransportState::Connected,
                        std::time::Instant::now(),
                    );
                    self.camera.transport_connected(connected, now);
                    self.screen.transport_connected(connected, now);
                }
                // Connected: ICE and DTLS are up, so what the line sends leaves the peer.
                if matches!(
                    report,
                    MediaReportKind::TransportState(MediaTransportState::Connected)
                ) {
                    self.mic.line_flows();
                    transport_cc::feed_back(&self.negotiation.webrtc);
                }
                return Ok(vec![report]);
            }
            Event::CameraFlowing(watch) => {
                let mut reports = Vec::new();
                if self.camera.frames_flowing(watch) {
                    self.update_publications(&mut reports).await?;
                }
                return Ok(reports);
            }
            Event::CameraStalled(watch) => {
                if self.camera.first_frame_timed_out(watch) {
                    return self.camera_failed(None).await;
                }
            }
            Event::CameraOpened(opened) => {
                return self.camera_opened(opened).await;
            }
            Event::CameraCaptureFailed { serial, failure } => {
                return self.camera_capture_failed(serial, failure).await;
            }
            Event::ScreenFlowing(watch) => {
                let mut reports = Vec::new();
                if self.screen.frames_flowing(watch) {
                    self.update_publications(&mut reports).await?;
                }
                return Ok(reports);
            }
            Event::ScreenStalled(watch) => {
                if self.screen.first_frame_timed_out(watch) {
                    return self.screen_stalled().await;
                }
            }
            Event::ScreenOpened(opened) => {
                return self.screen_opened(opened).await;
            }
            Event::ScreenCaptureFailed { serial, flowed } => {
                return self.screen_capture_failed(serial, flowed).await;
            }
            Event::ScreenEnded(serial) => return self.screen_ended(serial).await,
            Event::BandwidthEstimated => {
                let mut reports = Vec::new();
                // Only the server's feedback moves the estimate; a call already known not to
                // have it stays at fixed rates.
                let usable = self.adaptation != Some(papo_sdk::SendAdaptation::Unavailable);
                if let Some(bps) = self.estimate.take().filter(|_| usable) {
                    self.report_adaptation(papo_sdk::SendAdaptation::Active, &mut reports);
                    if self.estimate.worth_logging(bps) {
                        crate::diagnostics::bandwidth_estimated(&self.negotiation.webrtc, bps);
                    }
                    self.send_rate.estimate(bps);
                    self.fit_video(&mut reports).await?;
                }
                return Ok(reports);
            }
            Event::LatencyChanged => {
                if let Some(latency) = recalculate_latency(&self.graph, &self.latency_queued) {
                    self.playback_offer.latency(latency);
                }
            }
            Event::PadAdded(pad, _block) => match self.negotiation.track(&pad) {
                Some(ReceiveTrack::Video(id)) => {
                    let codec = self.codec.ok_or(MediaFatalError::UnsupportedCodec)?;
                    self.video.attach(&self.graph, &pad, id, codec)?;
                }
                Some(ReceiveTrack::Audio(id)) => self.audio.attach(&self.graph, &pad, id)?,
                None => {
                    let drain = Branch::discard(&self.graph, &pad)?;
                    self.drains.insert(pad, drain);
                }
            },
            Event::PadRemoved(pad) => {
                self.video.detach(&pad);
                self.audio.detach(&pad);
                self.drains.remove(&pad);
            }
            Event::Failure(Some(source), _) if self.mic.owns_capture(&source) => {
                let mut reports = Vec::new();
                self.mic
                    .failed(&self.graph, self.devices.as_ref(), &source, &mut reports);
                return Ok(reports);
            }
            Event::Failure(Some(source), error) if self.camera.owns(&source) => {
                return self.camera_failed_source(&source, Some(&error)).await;
            }
            Event::Failure(Some(source), _) if self.screen.owns(&source) => {
                return self.screen_failed(&source).await;
            }
            Event::Failure(Some(source), _)
                if source != *self.graph.upcast_ref::<gst::Object>()
                    && !source.has_as_ancestor(&self.graph) => {}
            Event::Failure(..) => return Err(MediaFatalError::DeviceError),
        }
        Ok(Vec::new())
    }
}
