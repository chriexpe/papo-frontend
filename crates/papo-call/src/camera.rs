//! The call's camera: what is asked of it (published or not, which way it faces, a local
//! preview) and what is open for it (the capture, the send line), kept in step by
//! [`Camera::reconcile`].
//!
//! - The capture is open while the camera is published or previewed, once the room's codec
//!   (so the encoder and the capture's format) is known. Publishing and previewing share it;
//!   turning either on or off attaches or detaches an arm and never reopens the device.
//! - Publication needs negotiation: the send line is made the first time and then stays
//!   negotiated as sending for the rest of the call. Turning publication off detaches the
//!   capture from it, so nothing is sent, and on attaches it again; each turn is told to the
//!   server by `voice_camera` and an offer (the engine's, `engine/camera_publish.rs`), which
//!   announces the camera again once its packets arrive. Turning on offers only once the
//!   encoder's first frame is out, so the offer carries the line's SSRC. Changing the line's direction instead
//!   would make the server's peer stop its receiver, and a new m-line per turn would grow the
//!   offer without bound. A preview alone never touches the line or the offer.
//! - The size and rate the line sends at, and suspension when the network can't carry it, are
//!   the send-rate owner's (`camera/congestion.rs`); suspension is not turning off.
//! - A publication counts as received once the server announces it (`camera/confirmation.rs`):
//!   not suspended before, and failed if it isn't announced in time.
//! - A failure (the device, the capture or the send line) closes the capture, stops
//!   publication and holds the camera closed until a new request: turning it on, a new facing
//!   or a new preview. Audio is never touched.

mod confirmation;
mod congestion;

pub(crate) use confirmation::CONFIRM_TIMEOUT;

use crate::{
    camera_capture::{CameraCapture, failure_of},
    camera_send::SendLine,
    cpu_video::CpuVideoDestination,
    diagnostics,
    graph_events::Event,
    negotiation::Codec,
    platform::MediaDevices,
    video_encoder::VideoEncoder,
};
use gstreamer as gst;
use papo_sdk::{
    CameraFacing, CameraFailure, CaptureState, InitialMediaSettings, MediaReportKind,
    VideoDestination,
};
use std::sync::Arc;
use tokio::sync::mpsc;

pub(crate) struct Camera {
    publish: bool,
    facing: CameraFacing,
    preview: Option<Arc<dyn VideoDestination>>,
    /// The latest `SetCamera` request, named by a failure.
    request: u64,
    /// Set by a failure; nothing opens until a new request clears it.
    failed: bool,
    encoder: Encoder,
    // Before the line: a capture's send arm feeds the line's input.
    capture: Option<OpenCapture>,
    line: Option<SendLine>,
    /// Numbers each attach of the capture to the line, so a late `CameraFlowing` is ignored.
    watch: u64,
    /// The encoder put out a frame from the capture attached under `watch`.
    flowing: bool,
    /// Where the line's watch says the first frame came.
    events: mpsc::Sender<Event>,
    /// The last offer went with the camera published: a change needs a new offer.
    published: bool,
    congestion: congestion::Congestion,
    /// Whether the server announces the publication.
    confirmation: confirmation::Confirmation,
    /// The capture state last reported.
    reported: CaptureState,
}

enum Encoder {
    /// The room's codec isn't known yet.
    NotYet,
    Chosen {
        codec: Codec,
        encoder: VideoEncoder,
    },
    /// No encoder for the room's codec here: the camera can't be used in this call.
    Missing,
}

struct OpenCapture {
    capture: CameraCapture,
    facing: CameraFacing,
    /// The host's camera choice it was opened under (`MediaDevices::camera_selection`).
    selection: u64,
}

/// What keeping the camera in step asks of the engine.
#[derive(Default)]
pub(crate) struct Steps {
    pub reports: Vec<MediaReportKind>,
    /// Publication started or stopped, or the line was made: the engine offers anew.
    pub offer: bool,
}

/// Where the camera opens and the graph it opens in.
pub(crate) struct Host<'a> {
    pub graph: &'a gst::Pipeline,
    pub peer: &'a gst::Element,
    pub devices: &'a dyn MediaDevices,
    /// Negotiation allows an offer now (an answer isn't awaited).
    pub negotiated: bool,
}

impl Camera {
    pub fn new(settings: &InitialMediaSettings, events: mpsc::Sender<Event>) -> Self {
        Self {
            publish: settings.camera_on,
            facing: settings.camera_facing,
            preview: None,
            request: 0,
            failed: false,
            encoder: Encoder::NotYet,
            capture: None,
            line: None,
            watch: 0,
            flowing: false,
            events,
            published: false,
            congestion: congestion::Congestion::default(),
            confirmation: confirmation::Confirmation::default(),
            reported: CaptureState::Inactive,
        }
    }

    /// The room's codec is known: chooses its encoder and so the capture's format.
    pub fn set_codec(&mut self, codec: Codec) {
        self.encoder = match VideoEncoder::choose(codec) {
            Ok(encoder) => Encoder::Chosen { codec, encoder },
            Err(_) => Encoder::Missing,
        };
    }

    pub fn set_publish(&mut self, on: bool, request: u64) {
        self.request = request;
        self.publish = on;
        if on {
            self.failed = false;
        }
    }

    pub fn set_facing(&mut self, facing: CameraFacing) {
        if self.facing != facing {
            self.facing = facing;
            self.failed = false;
        }
    }

    /// Shows the camera in `destination`, or stops; the previous destination is the SDK's to
    /// revoke. A destination this engine can't fill is left empty, with a diagnostic, and
    /// doesn't keep the camera open.
    pub fn set_preview(&mut self, destination: Option<Arc<dyn VideoDestination>>) {
        let destination = destination.filter(|destination| {
            let fillable = CpuVideoDestination::of(destination.as_ref()).is_some();
            if !fillable {
                diagnostics::preview_destination_unsupported();
            }
            fillable
        });
        if destination.is_some() {
            self.failed = false;
        }
        self.preview = destination;
    }

    /// Opens, attaches, detaches and closes what the camera needs now.
    pub async fn reconcile(&mut self, host: &Host<'_>) -> Steps {
        let mut steps = Steps::default();
        let wanted = self.publish || self.preview.is_some();
        if !wanted {
            self.capture = None;
            self.report(CaptureState::Inactive, &mut steps);
        } else if !self.failed
            && let Err(failure) = self.open(host, &mut steps).await
        {
            return self.fail(failure, host.negotiated, steps);
        }
        if !self.publish {
            // At once, even while an answer is awaited: nothing is sent while turned off.
            self.stop_publication(host.negotiated, &mut steps).await;
        } else if self.congestion.suspended {
            self.pause_publication().await;
        } else if host.negotiated
            && let Err(failure) = self.publication(host, &mut steps)
        {
            return self.fail(failure, host.negotiated, steps);
        }
        steps
    }

    /// Opens the capture for the current facing and gives the preview its arm.
    async fn open(&mut self, host: &Host<'_>, steps: &mut Steps) -> Result<(), CameraFailure> {
        let format = match &self.encoder {
            Encoder::Chosen { encoder, .. } => encoder.raw_format(),
            Encoder::Missing => return Err(CameraFailure::Unavailable),
            // The capture's format comes with the codec: it waits for it.
            Encoder::NotYet => return Ok(()),
        };
        // A new facing, or another camera chosen, is another device.
        let selection = host.devices.camera_selection();
        if self
            .capture
            .as_ref()
            .is_some_and(|open| open.facing != self.facing || open.selection != selection)
        {
            self.capture = None;
        }
        if self.capture.is_none() {
            let source = host
                .devices
                .camera(self.facing)
                .ok_or(CameraFailure::Unavailable)?;
            self.capture = Some(OpenCapture {
                capture: CameraCapture::open(host.graph, source, format)?,
                facing: self.facing,
                selection,
            });
            self.report(CaptureState::Active, steps);
        }
        let Some(open) = self.capture.as_mut() else {
            return Ok(());
        };
        match &self.preview {
            Some(destination) => open
                .capture
                .preview_to(host.graph, Arc::clone(destination))
                .await
                .map_err(|_| CameraFailure::Unavailable),
            None => {
                open.capture.stop_preview().await;
                Ok(())
            }
        }
    }

    /// Detaches the capture from the line; the server hears of it once an offer is allowed.
    async fn stop_publication(&mut self, negotiated: bool, steps: &mut Steps) {
        if let Some(open) = self.capture.as_mut() {
            open.capture.stop_publishing().await;
        }
        if let Some(line) = self.line.as_mut() {
            line.stop_expecting();
        }
        self.flowing = false;
        // A suspension was for the publication that stopped; the next one starts sending.
        self.congestion.suspended = false;
        if negotiated && std::mem::take(&mut self.published) {
            self.confirmation.forget();
            steps.offer = true;
        }
    }

    /// Detaches the capture from the line for the network, not the person: no offer, and the
    /// server still has the camera published.
    async fn pause_publication(&mut self) {
        if let Some(open) = self.capture.as_mut() {
            open.capture.stop_publishing().await;
        }
        if let Some(line) = self.line.as_mut() {
            line.stop_expecting();
        }
    }

    /// Publishes the capture; only once negotiation allows an offer. The offer waits for the
    /// encoder's first frame (`frames_flowing`): by then the line's format and SSRC are known
    /// and go in the offer, which the server needs to tell the camera's packets apart. A
    /// capture that never reaches the encoder fails through the line's watch instead.
    fn publication(&mut self, host: &Host<'_>, steps: &mut Steps) -> Result<(), CameraFailure> {
        let Some(open) = self.capture.as_mut() else {
            // Not open yet (the codec is awaited) or failed: nothing to publish.
            return Ok(());
        };
        let Encoder::Chosen { codec, encoder } = &self.encoder else {
            return Err(CameraFailure::Unavailable);
        };
        let line = match &mut self.line {
            Some(line) => line,
            empty => {
                // Until the send-rate owner says otherwise: as captured, at the fixed rate.
                let start = self
                    .congestion
                    .target
                    .unwrap_or((open.capture.size(), crate::send_rate::FIXED_BPS));
                let line = SendLine::new(
                    host.graph,
                    host.peer,
                    *codec,
                    encoder,
                    open.capture.caps(),
                    start,
                )
                .map_err(|_| CameraFailure::Unavailable)?;
                empty.insert(line)
            }
        };
        if !open.capture.publishing() {
            line.take(open.capture.caps());
            open.capture
                .publish_to(host.graph, line.input())
                .map_err(|_| CameraFailure::Unavailable)?;
            if self.published {
                // Back after a pause for bandwidth: receivers need a picture to start from.
                line.keyframe();
            }
            // The device or encoder can fail after accepting Playing.
            self.watch += 1;
            self.flowing = false;
            let (events, watch) = (self.events.clone(), self.watch);
            line.expect_frames(move || {
                // A full queue has already ended the call (the engine's overflow).
                let _ = events.try_send(Event::CameraFlowing(watch));
            });
        }
        if self.flowing && !std::mem::replace(&mut self.published, true) {
            steps.offer = true;
        }
        Ok(())
    }

    /// The line's watch saw the first frame of the capture attached under `watch`; returns
    /// whether that is still the current one, so the camera is reconciled (and offered).
    pub fn frames_flowing(&mut self, watch: u64) -> bool {
        let current = watch == self.watch && self.publish && !self.failed;
        if current {
            self.flowing = true;
        }
        current
    }

    /// An element of the capture or the send line failed, with `error` if it said why.
    pub fn failed(&mut self, error: Option<&gst::glib::Error>, negotiated: bool) -> Steps {
        let failure = error.map_or(CameraFailure::Unavailable, failure_of);
        self.fail(failure, negotiated, Steps::default())
    }

    /// Closes the capture and stops publication after a failure, keeping the `steps` made so
    /// far (an offer already due stays due).
    fn fail(&mut self, failure: CameraFailure, negotiated: bool, mut steps: Steps) -> Steps {
        self.capture = None;
        if let Some(line) = self.line.as_mut() {
            line.stop_expecting();
        }
        self.flowing = false;
        self.failed = true;
        self.publish = false;
        self.congestion.suspended = false;
        self.confirmation.forget();
        // Waiting for an answer, the line stops at the next reconcile instead.
        if negotiated && std::mem::take(&mut self.published) {
            steps.offer = true;
        }
        self.report(CaptureState::Unavailable, &mut steps);
        steps.reports.push(MediaReportKind::CameraFailed {
            failure,
            request: self.request,
        });
        steps
    }

    fn report(&mut self, state: CaptureState, steps: &mut Steps) {
        if self.reported != state {
            self.reported = state;
            steps.reports.push(MediaReportKind::CameraCapture(state));
        }
    }

    pub fn owns(&self, source: &gst::Object) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|open| open.capture.owns(source))
            || self.line.as_ref().is_some_and(|line| line.owns(source))
    }

    /// The next reconcile will open the device: the camera is wanted and nothing holds it back.
    pub fn will_open(&self) -> bool {
        (self.publish || self.preview.is_some())
            && self.capture.is_none()
            && !self.failed
            && matches!(self.encoder, Encoder::Chosen { .. })
    }

    /// The camera is wanted: published or previewed.
    pub fn wanted(&self) -> bool {
        self.publish || self.preview.is_some()
    }

    /// The call is ending: the preview gets no more frames and the device is let go.
    pub fn release(&mut self) {
        if let Some(destination) = self.preview.take() {
            destination.revoke();
        }
        self.capture = None;
    }
}

#[cfg(test)]
#[path = "camera_tests.rs"]
mod tests;
