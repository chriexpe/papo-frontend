//! Turns the graph's signals (ICE candidates, transport state, pads, bus errors, latency changes)
//! into events queued for the engine. What each event means for the call belongs to `engine.rs`.

use crate::{
    camera_capture::CameraCapture,
    diagnostics,
    negotiation::connect_ice,
    pipeline::{MediaResult, PadProbe},
    screen_capture::ScreenCapture,
    transmission_gate::TransmissionGate,
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_webrtc as rtc;
use papo_sdk::{
    CameraFacing, CameraFailure, MediaReportKind, MediaStartError, MediaTransportState,
    ScreenSource,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub(crate) enum Event {
    Report(MediaReportKind),
    PadAdded(gst::Pad, PadProbe),
    PadRemoved(gst::Pad),
    /// An element failed: which (if the bus said), and the error it posted.
    Failure(Option<gst::Object>, gst::glib::Error),
    /// An element's latency changed (a jitter buffer or decoder starting, a device's buffering),
    /// or the graph started playing, which is when its first latency is known: the graph's
    /// latency must be worked out (again). GStreamer leaves that to the application.
    LatencyChanged,
    /// The camera's encoder put out its first frame from the capture attached under this watch
    /// (`Camera::frames_flowing`).
    CameraFlowing(u64),
    /// The camera's capture attached under this watch produced no encoded frame in time.
    CameraStalled(u64),
    /// Off-loop camera device open completed for this serial.
    CameraOpened(OpenedCamera),
    /// The isolated camera capture pipeline for `serial` posted a bus error.
    CameraCaptureFailed {
        serial: u64,
        failure: CameraFailure,
    },
    /// The shared screen's encoder put out its first frame from the capture attached under this
    /// watch (`Screen::frames_flowing`).
    ScreenFlowing(u64),
    /// The shared screen's capture attached under this watch produced no encoded frame in time.
    ScreenStalled(u64),
    /// Off-loop screen source open completed for this serial.
    ScreenOpened(OpenedScreen),
    /// The isolated screen capture pipeline for `serial` posted a bus error (`flowed` records
    /// whether the capture had produced a frame before the error).
    ScreenCaptureFailed {
        serial: u64,
        flowed: bool,
    },
    /// The source of the screen capture with this serial ended (`Screen::source_ended`).
    ScreenEnded(u64),
    /// The uplink's estimator has a newer estimate (`BandwidthEstimate::take`).
    BandwidthEstimated,
}

/// Bounded handle to the engine's event queue that enforces the call's overflow contract:
/// a full queue cancels `overflow` (ending the call rather than silently dropping events or
/// leaving an async publication permanently pending).
#[derive(Clone)]
pub(crate) struct EventQueue {
    tx: mpsc::Sender<Event>,
    overflow: CancellationToken,
}

impl EventQueue {
    pub(crate) fn new(tx: mpsc::Sender<Event>, overflow: CancellationToken) -> Self {
        Self { tx, overflow }
    }

    /// Pushes `event` without blocking; on `Full`, cancels `overflow` and drops `event` (running
    /// RAII cleanup on any owned capture pipelines and screen sources).
    pub(crate) fn push(&self, event: Event) {
        if let Err(mpsc::error::TrySendError::Full(_)) = self.tx.try_send(event) {
            self.overflow.cancel();
        }
    }
}

/// Result of opening and starting a camera capture off the engine's command loop.
pub(crate) struct OpenedCamera {
    pub serial: u64,
    pub facing: CameraFacing,
    pub selection: u64,
    pub result: Result<CameraCapture, CameraFailure>,
}

/// Result of opening and starting a screen capture off the engine's command loop.
/// Field drop order ensures `result` returns its capture pipeline to `Null` before `source`
/// releases the host's screen handle.
pub(crate) struct OpenedScreen {
    pub serial: u64,
    pub result: MediaResult<ScreenCapture>,
    pub source: Arc<dyn ScreenSource>,
}

/// Works out the graph's latency again after a `LatencyChanged`, and returns it when it could
/// be read. On the engine's worker, never a streaming thread. A failure keeps the previous
/// latency.
pub(crate) fn recalculate_latency(
    graph: &gst::Pipeline,
    latency_queued: &AtomicBool,
) -> Option<gst::ClockTime> {
    // Cleared first: a change during the recalculation queues another.
    latency_queued.store(false, Ordering::Release);
    if graph.recalculate_latency().is_err() {
        diagnostics::latency_unchanged();
        return None;
    }
    let latency = graph_latency(graph)?;
    diagnostics::latency(latency);
    Some(latency)
}

/// The latency the graph's sinks play at, when it can be read.
fn graph_latency(graph: &gst::Pipeline) -> Option<gst::ClockTime> {
    let mut query = gst::query::Latency::new();
    graph.query(&mut query).then(|| query.result().1)
}

/// Queues the graph's signals as events. A full queue cancels `overflow`: the engine fell behind
/// and ends the call rather than lose an event. `latency_queued` is set while a
/// `LatencyChanged` waits, so a burst of changes takes one slot; the engine clears it first.
/// What the microphone's speech detector says goes to `gate` as it is posted, never queued: the
/// valve must follow speech within a buffer.
pub(crate) fn connect(
    graph: &gst::Pipeline,
    peer: &gst::Element,
    queue: EventQueue,
    latency_queued: Arc<AtomicBool>,
    gate: TransmissionGate,
) -> Result<(), MediaStartError> {
    let push = move |event| queue.push(event);
    let ice = push.clone();
    connect_ice(peer, move |report| ice(Event::Report(report)));
    let state = push.clone();
    peer.connect_notify(Some("connection-state"), move |peer, _| {
        use rtc::WebRTCPeerConnectionState as S;
        let state_value = match peer.property::<S>("connection-state") {
            S::Connecting => MediaTransportState::Connecting,
            S::Connected => MediaTransportState::Connected,
            S::Disconnected => MediaTransportState::Disconnected,
            S::Failed => MediaTransportState::Failed,
            S::Closed => MediaTransportState::Closed,
            _ => MediaTransportState::New,
        };
        state(Event::Report(MediaReportKind::TransportState(state_value)));
    });
    let added = push.clone();
    peer.connect_pad_added(move |_, pad| {
        if pad.direction() == gst::PadDirection::Src {
            added(Event::PadAdded(pad.clone(), PadProbe::block(pad)));
        }
    });
    let removed = push.clone();
    peer.connect_pad_removed(move |_, pad| {
        if pad.direction() == gst::PadDirection::Src {
            removed(Event::PadRemoved(pad.clone()));
        }
    });
    let bus = graph.bus().ok_or(MediaStartError::Internal)?;
    bus.set_sync_handler(move |_, message| {
        match message.view() {
            gst::MessageView::Error(error) => {
                diagnostics::graph_error(error);
                push(Event::Failure(message.src().cloned(), error.error()));
            }
            gst::MessageView::Element(element) => {
                if let Some(fields) = element.structure() {
                    gate.voice_activity(message.src(), fields);
                }
            }
            // Posted from a streaming thread, which must not recalculate: the engine does.
            gst::MessageView::Latency(_) if !latency_queued.swap(true, Ordering::AcqRel) => {
                push(Event::LatencyChanged);
            }
            // Only the graph itself is a pipeline.
            gst::MessageView::StateChanged(change)
                if change.current() == gst::State::Playing
                    && message
                        .src()
                        .is_some_and(|source| source.is::<gst::Pipeline>())
                    && !latency_queued.swap(true, Ordering::AcqRel) =>
            {
                push(Event::LatencyChanged);
            }
            _ => {}
        }
        gst::BusSyncReply::Drop
    });
    Ok(())
}
