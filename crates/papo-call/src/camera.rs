//! The call's camera: what is asked of it (published or not, which way it faces, a local
//! preview) and what is open for it (the capture, the send line), kept in step by
//! [`Camera::reconcile`].
//!
//! - The capture is open while the camera is published or previewed, once the room's codec
//!   (so the encoder and the capture's format) is known. Publishing and previewing share it;
//!   turning either on or off attaches or detaches an arm and never reopens the device.
//! - Publishing the capture is a [`Publication`] (`publication.rs`): its send line, made once
//!   and kept for the call, the offers that turn it on and off, the server's announcement and
//!   suspension for bandwidth (the send-rate owner's decision; not turning off). A preview alone
//!   never touches the line or the offer.
//! - A failure (the device, the capture or the send line) closes the capture, stops
//!   publication and holds the camera closed until a new request: turning it on, a new facing
//!   or a new preview. Audio is never touched.

mod wanted;

use crate::attempt_workers::AttemptWorkers;
use crate::{
    camera_capture::{CameraCapture, CameraMonitor, failure_of},
    cpu_video::CpuVideoDestination,
    diagnostics,
    graph_events::{Event, EventQueue, OpenedCamera},
    negotiation::Codec,
    pipeline::MediaResult,
    publication::{Encoder, Feed, Host, Publication, Steps},
    send_line::LineStart,
    send_rate::{FIXED_BPS, Size, VideoTarget},
    video_encoder::{VideoContent, VideoEncoder},
};
use gstreamer as gst;
use gstreamer_app as app;
use papo_sdk::{
    CameraFacing, CameraFailure, CaptureState, InitialMediaSettings, MediaReportKind,
    VideoDestination,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

pub(crate) struct Camera {
    capture_workers: AttemptWorkers,
    publish: bool,
    facing: CameraFacing,
    preview: Option<Arc<dyn VideoDestination>>,
    /// The latest `SetCamera` request, named by a failure.
    request: u64,
    /// Set by a failure; nothing opens until a new request clears it.
    failed: bool,
    encoder: Encoder,
    // Before the line: a capture's send arm feeds the publication's line.
    capture: Option<OpenCapture>,
    /// In-flight non-blocking open on a blocking worker, fenced by `serial`.
    opening: Option<PendingOpen>,
    open_serial: u64,
    events: EventQueue,
    publication: Publication,
    /// The capture state last reported.
    reported: CaptureState,
}

struct PendingOpen {
    serial: u64,
    facing: CameraFacing,
    selection: u64,
    cancelled: Option<Arc<AtomicBool>>,
    /// Terminal capture error observed for `serial` before `Event::CameraOpened` arrived.
    terminal_failure: Option<CameraFailure>,
}

impl PendingOpen {
    /// Disarms cancellation once the capture is installed so runtime errors keep firing.
    fn disarm(&mut self) {
        self.cancelled = None;
    }
}

impl Drop for PendingOpen {
    fn drop(&mut self) {
        if let Some(cancelled) = &self.cancelled {
            cancelled.store(true, Ordering::Release);
        }
    }
}

struct OpenCapture {
    capture: CameraCapture,
    facing: CameraFacing,
    /// The host's camera choice it was opened under (`MediaDevices::camera_selection`).
    selection: u64,
    serial: u64,
}

impl Feed for CameraCapture {
    fn feeding(&self) -> bool {
        self.publishing()
    }

    fn feed(&mut self, _graph: &gst::Pipeline, input: &app::AppSrc) -> MediaResult<()> {
        self.publish_to(input)
    }

    async fn starve(&mut self) {
        self.stop_publishing().await;
    }

    fn caps(&self) -> Option<gst::Caps> {
        Some(CameraCapture::caps(self).clone())
    }
}

impl Camera {
    pub fn new(
        settings: &InitialMediaSettings,
        events: EventQueue,
        capture_workers: AttemptWorkers,
    ) -> Self {
        Self {
            capture_workers,
            publish: settings.camera_on,
            facing: settings.camera_facing,
            preview: None,
            request: 0,
            failed: false,
            encoder: Encoder::NotYet,
            capture: None,
            opening: None,
            open_serial: 0,
            publication: Publication::new(
                events.clone(),
                Event::CameraFlowing,
                Event::CameraStalled,
            ),
            events,
            reported: CaptureState::Inactive,
        }
    }

    /// The room's codec is known: chooses its encoder and so the capture's format.
    pub fn set_codec(&mut self, codec: Codec) {
        self.encoder = Encoder::choose(codec);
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
        if !self.wanted() {
            self.cancel_opening();
            self.capture = None;
            self.report(CaptureState::Inactive, &mut steps);
        } else if !self.failed
            && let Err(failure) = self.open(host).await
        {
            return self.fail(failure, host.negotiated, steps);
        }
        let feed = self.capture.as_mut().map(|open| &mut open.capture);
        if !self.publish {
            // At once, even while an answer is awaited: nothing is sent while turned off.
            self.publication
                .stop(feed, host.negotiated, &mut steps)
                .await;
        } else if self.publication.suspended() {
            self.publication.pause(feed).await;
        } else if host.negotiated
            && let Err(failure) = self.publish_capture(host, &mut steps)
        {
            return self.fail(failure, host.negotiated, steps);
        }
        steps
    }

    /// Starts opening and transitioning the capture to `Playing` off-loop when needed, and keeps
    /// the preview arm aligned once the capture is open.
    async fn open(&mut self, host: &Host<'_>) -> Result<(), CameraFailure> {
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
            let matching_pending = self.opening.as_ref().is_some_and(|pending| {
                pending.facing == self.facing && pending.selection == selection
            });
            if !matching_pending {
                self.cancel_opening();
                let source = host
                    .devices
                    .camera(self.facing)
                    .ok_or(CameraFailure::Unavailable)?;
                self.open_serial += 1;
                let serial = self.open_serial;
                let facing = self.facing;
                let cancelled = Arc::new(AtomicBool::new(false));
                let task_cancelled = Arc::clone(&cancelled);
                let events = self.events.clone();
                self.opening = Some(PendingOpen {
                    serial,
                    facing,
                    selection,
                    cancelled: Some(cancelled),
                    terminal_failure: None,
                });
                self.capture_workers.spawn_blocking(move || {
                    let result = CameraCapture::open(
                        source,
                        format,
                        Some(CameraMonitor {
                            events: events.clone(),
                            serial,
                            cancelled: Arc::clone(&task_cancelled),
                        }),
                    );
                    if task_cancelled.load(Ordering::Acquire) {
                        drop(result);
                        return;
                    }
                    events.push(Event::CameraOpened(OpenedCamera {
                        serial,
                        facing,
                        selection,
                        result,
                    }));
                });
            }
            return Ok(());
        }
        let Some(open) = self.capture.as_mut() else {
            return Ok(());
        };
        match &self.preview {
            Some(destination) => open
                .capture
                .preview_to(Arc::clone(destination))
                .await
                .map_err(|_| CameraFailure::Unavailable),
            None => {
                open.capture.stop_preview().await;
                Ok(())
            }
        }
    }

    /// Completes a non-blocking capture open if it still matches the current request; stale or
    /// cancelled opens drop their capture pipeline off-loop without blocking the engine.
    pub fn finish_open(&mut self, opened: OpenedCamera, host: &Host<'_>) -> Steps {
        let mut steps = Steps::default();
        let current = self.opening.as_ref().is_some_and(|pending| {
            pending.serial == opened.serial
                && pending.facing == self.facing
                && pending.selection == host.devices.camera_selection()
        }) && self.wanted()
            && !self.failed;
        if !current {
            self.capture_workers.spawn_blocking(move || drop(opened));
            return steps;
        }
        let Some(mut pending) = self.opening.take() else {
            self.capture_workers.spawn_blocking(move || drop(opened));
            return steps;
        };
        match &self.encoder {
            Encoder::Chosen { .. } => {}
            Encoder::Missing => {
                self.capture_workers.spawn_blocking(move || drop(opened));
                return self.fail(CameraFailure::Unavailable, host.negotiated, steps);
            }
            Encoder::NotYet => {
                self.capture_workers.spawn_blocking(move || drop(opened));
                return steps;
            }
        }
        if let Some(failure) = pending.terminal_failure {
            self.capture_workers.spawn_blocking(move || drop(opened));
            return self.fail(failure, host.negotiated, steps);
        }
        match opened.result {
            Ok(capture) => {
                pending.disarm();
                self.capture = Some(OpenCapture {
                    capture,
                    facing: opened.facing,
                    selection: opened.selection,
                    serial: opened.serial,
                });
                self.report(CaptureState::Active, &mut steps);
                steps
            }
            Err(failure) => self.fail(failure, host.negotiated, steps),
        }
    }

    /// A bus error posted by the isolated camera capture pipeline for `serial`. Retained on
    /// `PendingOpen` if `Event::CameraOpened` has not arrived yet; applied immediately if `serial`
    /// is the installed capture; ignored if stale.
    pub fn capture_failed(
        &mut self,
        serial: u64,
        failure: CameraFailure,
        negotiated: bool,
    ) -> Option<Steps> {
        if self
            .capture
            .as_ref()
            .is_some_and(|open| open.serial == serial)
        {
            return Some(self.fail(failure, negotiated, Steps::default()));
        }
        if let Some(pending) = self
            .opening
            .as_mut()
            .filter(|pending| pending.serial == serial)
        {
            pending.terminal_failure.get_or_insert(failure);
        }
        None
    }

    fn cancel_opening(&mut self) {
        self.opening = None;
    }

    /// Publishes the open capture (`Publication::publish`); only once negotiation allows an
    /// offer. Not open yet (the codec is awaited) or failed: nothing to publish.
    fn publish_capture(&mut self, host: &Host<'_>, steps: &mut Steps) -> Result<(), CameraFailure> {
        let Some(open) = self.capture.as_mut() else {
            return Ok(());
        };
        let Encoder::Chosen { codec, encoder } = &self.encoder else {
            return Err(CameraFailure::Unavailable);
        };
        // Until the send-rate owner says otherwise: as captured, at the fixed rate.
        let start = LineStart {
            size: Some(open.capture.size()),
            bitrate_bps: FIXED_BPS,
            content: VideoContent::Camera,
            max_frames_per_second: None,
        };
        self.publication
            .publish(host, (*codec, encoder), start, &mut open.capture, steps)
            .map_err(|_| CameraFailure::Unavailable)
    }

    /// The line's watch saw the first frame of the capture attached under `watch`; returns
    /// whether that is still the current one, so the camera is reconciled (and offered).
    pub fn frames_flowing(&mut self, watch: u64) -> bool {
        let wanted = self.publish && !self.failed;
        self.publication.frames_flowing(watch, wanted)
    }

    /// Whether a first-frame timeout for `watch` still applies to the current active camera feed.
    pub fn first_frame_timed_out(&self, watch: u64) -> bool {
        let wanted = self.publish && !self.failed;
        self.publication.first_frame_timed_out(watch, wanted)
    }

    /// An element of the capture or the send line failed, with `error` if it said why. Attempts
    /// bounded in-line software recovery when the failure originated from the line's encoder.
    pub async fn failed_source(
        &mut self,
        graph: &gst::Pipeline,
        source: &gst::Object,
        error: Option<&gst::glib::Error>,
        negotiated: bool,
    ) -> Steps {
        if self.publication.owns_encoder(source)
            && self.publication.can_recover_encoder()
            && let Encoder::Chosen { codec, .. } = &self.encoder
        {
            let codec = *codec;
            if let Ok(software) = VideoEncoder::software(codec) {
                let feed = self.capture.as_mut().map(|open| &mut open.capture);
                if self
                    .publication
                    .recover_encoder(graph, &software, feed)
                    .await
                    .is_ok()
                {
                    self.encoder = Encoder::Chosen {
                        codec,
                        encoder: software,
                    };
                    diagnostics::encoder_recovered("camera");
                    return Steps::default();
                }
            }
        }
        let line_error = self.publication.owns(source);
        let tail_error = self.publication.owns_tail(source);
        let failure = error.map_or(CameraFailure::Unavailable, failure_of);
        self.fail_with(
            failure,
            line_error,
            tail_error,
            negotiated,
            Steps::default(),
        )
    }

    /// An element of the capture or the send line failed, with `error` if it said why.
    pub fn failed(&mut self, error: Option<&gst::glib::Error>, negotiated: bool) -> Steps {
        let failure = error.map_or(CameraFailure::Unavailable, failure_of);
        self.fail(failure, negotiated, Steps::default())
    }

    /// Closes the capture and stops publication after a failure, keeping the `steps` made so
    /// far (an offer already due stays due).
    fn fail(&mut self, failure: CameraFailure, negotiated: bool, steps: Steps) -> Steps {
        self.fail_with(failure, false, false, negotiated, steps)
    }

    fn fail_with(
        &mut self,
        failure: CameraFailure,
        line_error: bool,
        tail_error: bool,
        negotiated: bool,
        mut steps: Steps,
    ) -> Steps {
        self.cancel_opening();
        self.capture = None;
        if line_error {
            self.publication
                .fail_line(tail_error, negotiated, &mut steps);
        } else {
            self.publication.fail(negotiated, &mut steps);
        }
        self.failed = true;
        self.publish = false;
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
            || self.publication.owns(source)
    }

    /// The call is ending: the preview gets no more frames and the device is let go.
    pub fn release(&mut self) {
        self.cancel_opening();
        if let Some(destination) = self.preview.take() {
            destination.revoke();
        }
        self.capture = None;
    }
}

/// The publication's confirmation and congestion, as the engine and the tests reach them.
impl Camera {
    /// The last offer published the camera.
    pub fn published(&self) -> bool {
        self.publication.published()
    }

    /// The server announces this peer's camera as `announced`, at `now`.
    pub fn announced(&mut self, announced: bool, now: Instant) {
        self.publication.announced(announced, now);
    }

    /// An answer arrived at `now` (before the camera reconciles for it).
    pub fn answered(&mut self, now: Instant) {
        self.publication.answered(now);
    }

    /// The transport connected (`true`) or dropped, at `now`.
    pub fn transport_connected(&mut self, connected: bool, now: Instant) {
        self.publication.transport_connected(connected, now);
    }

    /// The server announces the camera (what the person sees as "on" for everyone else).
    pub fn received(&self) -> bool {
        self.publication.received()
    }

    /// The camera is still on and unannounced at `now`, past its deadline.
    pub fn unannounced_at(&self, now: Instant) -> bool {
        self.publication.unannounced_at(self.publish, now)
    }

    /// The source size of a camera the person publishes, while its capture is open: what the
    /// send-rate owner fits.
    pub fn sending_source(&self) -> Option<Size> {
        if !self.publish {
            return None;
        }
        self.capture.as_ref().map(|open| open.capture.size())
    }

    /// Applies the owner's `target`; returns whether suspension changed, so the camera must be
    /// reconciled.
    pub fn apply(&mut self, target: VideoTarget) -> bool {
        self.publication.apply(target)
    }

    /// Whether the budget can't carry the camera now: nothing is sent.
    pub fn suspended(&self) -> bool {
        self.publication.suspended()
    }

    /// What the encoder put out over the last full window, in bits per second.
    pub fn encoded_bps(&mut self, now: Instant) -> Option<u32> {
        let feeding = self
            .capture
            .as_ref()
            .is_some_and(|open| open.capture.publishing());
        self.publication.encoded_bps(now, feeding)
    }
}

#[cfg(test)]
#[path = "camera_tests.rs"]
mod tests;
