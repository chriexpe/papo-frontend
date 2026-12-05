//! Implements the SDK lease with a bounded FIFO and separate stop signal. GStreamer state and
//! teardown live on a blocking worker, whose supervisor reports drain after the worker exits. The
//! SDK's commands are `engine/commands.rs`'s, the graph's events `engine/events.rs`'s, publishing
//! the camera and the shared screen `engine/publications.rs`'s. The round trip is read on a timer
//! while connected (`round_trip.rs`) and reported only when it changes; a report that finds the
//! sink full is dropped, never ending the call, and the next reading offers it again. A call with
//! an echo reference offers its output to the client's players (`local_playback.rs`) once its
//! latency is known. When it stops, it takes no more of their sound, silences its output and
//! withdraws the offer first, so the players move without waiting for the network to close, and
//! nothing the call still held is heard after they do.

use crate::{
    audio_processing::{EchoReference, Processing},
    bandwidth_estimate::BandwidthEstimate,
    call_input::CallInputs,
    camera::Camera,
    diagnostics,
    graph_events::{Event, connect},
    ice::IceConfig,
    local_playback::{CallOffer, LocalPlayback},
    mic::Mic,
    negotiation::{Codec, Negotiation},
    pipeline::{Branch, MediaResult, element},
    platform::MediaDevices,
    receive_audio::ReceiveAudio,
    receive_video::ReceiveVideo,
    round_trip::{ROUND_TRIP_PERIOD, RoundTrip},
    screen::Screen,
    send_rate::{SendRate, Size, VideoTarget},
    slots::ReceiveSlots,
    test_session::{CallLineRegistration, CallLines},
    transmission_gate::TransmissionGate,
    transport_metrics::TransportMetrics,
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{
    CallAttemptId, CameraTransmission, IceServerConfig, InitialMediaSettings, MediaCommand,
    MediaFatalError, MediaReport, MediaReportKind, MediaReportSink, MediaStartError,
    ScreenTransmission, SendAdaptation,
};
use std::sync::{Arc, atomic::AtomicBool};
use tokio::{runtime::Handle, sync::mpsc};
use tokio_util::sync::CancellationToken;

mod commands;
mod events;
mod publications;
mod send_rate;

pub(crate) const QUEUE_CAPACITY: usize = 128;

/// The longest the call waits for a Test microphone to let the device go before opening it:
/// the test looks every 50 ms.
const TEST_YIELD: std::time::Duration = std::time::Duration::from_millis(200);

/// Bounded FIFO window of signalled CSRC IDs remembered for best-effort SSRC avoidance when
/// creating camera or screen video send lines.
const MAX_SEEN_CSRCS: usize = 64;

pub(crate) struct Engine {
    graph: gst::Pipeline,
    negotiation: Negotiation,
    devices: Arc<dyn MediaDevices>,
    mic: Mic,
    camera: Camera,
    screen: Screen,
    /// The uplink's estimator, when this host has one.
    estimate: BandwidthEstimate,
    /// The one owner of what the call sends.
    send_rate: SendRate,
    /// The camera source the owner fits, and whether it fits a shared screen.
    rate_source: Option<Size>,
    rate_screen: bool,
    /// What the owner last asked of each, as logged.
    camera_target: Option<VideoTarget>,
    screen_target: Option<VideoTarget>,
    /// What was last reported: the camera's transmission, and whether the call adapts.
    transmission: Option<CameraTransmission>,
    screen_transmission: Option<ScreenTransmission>,
    adaptation: Option<SendAdaptation>,
    audio: ReceiveAudio,
    video: ReceiveVideo,
    drains: std::collections::HashMap<gst::Pad, Branch>,
    events: mpsc::Receiver<Event>,
    overflow: CancellationToken,
    settings: InitialMediaSettings,
    slots: ReceiveSlots,
    codec: Option<Codec>,
    /// Reports from construction, sent once `run` has a sink.
    started: Vec<MediaReportKind>,
    /// Set by the lease while a `DevicesChanged` waits; cleared before one is handled.
    devices_queued: Arc<AtomicBool>,
    /// Set while a `LatencyChanged` waits; cleared before one is handled.
    latency_queued: Arc<AtomicBool>,
    /// The call's output offered to the client's players.
    playback_offer: CallOffer,
    round_trip: RoundTrip,
    /// The connection's measurements per statistics window, from the round trip's replies.
    transport_metrics: TransportMetrics,
    /// The microphone line offered to the device tests, with whether its microphone is open.
    test_line: Option<CallLineRegistration>,
    /// Bounded recent RFC 3550 CSRC assignment IDs learned from `SetVideoSlotPlan`. Best-effort
    /// avoidance: pre-snapshot RTP or SDK-filtered routes can still enter GStreamer's `rtpsession`
    /// unobserved before a send line is created.
    seen_csrcs: Vec<u32>,
}

impl Engine {
    pub fn new(
        devices: Arc<dyn MediaDevices>,
        slots: ReceiveSlots,
        ice: Vec<IceServerConfig>,
        settings: InitialMediaSettings,
        stop: &CancellationToken,
        devices_queued: Arc<AtomicBool>,
        gate: &TransmissionGate,
        local_playback: &LocalPlayback,
        call_lines: &CallLines,
    ) -> Result<Self, MediaStartError> {
        ensure_start_active(stop)?;
        diagnostics::initialize()?;
        ensure_start_active(stop)?;
        if !slots.is_supported() {
            return Err(MediaStartError::Internal);
        }
        let graph = gst::Pipeline::new();
        // Devices come and go mid-call; with a fixed clock, removing one that provided the clock
        // never stops the graph. A live graph with `pulsesink`, the default output here, already
        // selects the system clock (measured in a standalone pipeline).
        graph.use_clock(Some(&gst::SystemClock::obtain()));
        let peer = element("webrtcbin").map_err(|_| MediaStartError::DeviceUnavailable)?;
        peer.set_property_from_str("bundle-policy", "max-bundle");
        peer.set_property("latency", 120u32);
        IceConfig::from_servers(&ice).apply(&peer);
        graph.add(&peer).map_err(|_| MediaStartError::Internal)?;
        let (tx, events) = mpsc::channel(QUEUE_CAPACITY);
        let camera_events = tx.clone();
        let overflow = CancellationToken::new();
        let estimate = {
            let (tx, overflow) = (tx.clone(), overflow.clone());
            BandwidthEstimate::attach(&peer, move || {
                if let Err(mpsc::error::TrySendError::Full(_)) =
                    tx.try_send(Event::BandwidthEstimated)
                {
                    overflow.cancel();
                }
            })
        };
        let latency_queued = Arc::new(AtomicBool::new(false));
        connect(
            &graph,
            &peer,
            tx,
            overflow.clone(),
            Arc::clone(&latency_queued),
            gate.clone(),
        )?;
        ensure_start_active(stop)?;
        let volumes = settings.volumes;
        let reference = EchoReference::new();
        let mut processing = Processing::new(reference.as_ref(), settings.processing);
        processing.detect_speech(settings.mic_gate.sends == papo_sdk::Sends::Speech);
        let mic = Mic::new(&graph, &peer, volumes.input_percent, processing, gate)
            .map_err(|_| MediaStartError::DeviceUnavailable)?;
        let mut audio = ReceiveAudio::new(
            &graph,
            devices.as_ref(),
            settings.sound_off,
            volumes.output_percent,
            reference.as_ref().map(EchoReference::probe),
        )
        .map_err(|_| MediaStartError::DeviceUnavailable)?;
        let started = audio.speaker_fallback().into_iter().collect();
        let inputs = reference
            .is_some()
            .then(|| CallInputs::new(&graph, audio.mixer()));
        let playback_offer = CallOffer::new(local_playback, inputs);
        let test_line = Some(call_lines.open(mic.level_out.clone()));
        let mut engine = Self {
            graph,
            negotiation: Negotiation::new(peer),
            devices,
            mic,
            audio,
            events,
            overflow,
            camera: Camera::new(&settings, camera_events.clone()),
            screen: Screen::new(camera_events),
            send_rate: SendRate::new(estimate.available()),
            rate_source: None,
            rate_screen: false,
            camera_target: None,
            screen_target: None,
            transmission: None,
            screen_transmission: None,
            adaptation: None,
            estimate,
            settings,
            slots,
            video: ReceiveVideo::default(),
            drains: Default::default(),
            codec: None,
            started,
            devices_queued,
            latency_queued,
            playback_offer,
            round_trip: RoundTrip::default(),
            transport_metrics: TransportMetrics::default(),
            test_line,
            seen_csrcs: Vec::new(),
        };
        ensure_start_active(stop)?;
        if engine.graph.set_state(gst::State::Playing).is_err() {
            engine.drain(None);
            return Err(MediaStartError::DeviceUnavailable);
        }
        if stop.is_cancelled() {
            engine.drain(None);
            return Err(MediaStartError::Cancelled);
        }
        Ok(engine)
    }

    pub async fn run(
        &mut self,
        mut commands: mpsc::Receiver<MediaCommand>,
        stop: &CancellationToken,
        attempt: CallAttemptId,
        reports: &MediaReportSink,
    ) -> MediaResult<()> {
        send_reports(reports, attempt, std::mem::take(&mut self.started))?;
        let mut round_trip_timer = tokio::time::interval(ROUND_TRIP_PERIOD);
        round_trip_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let overflow = self.overflow.clone();
            tokio::select! {
                biased;
                () = stop.cancelled() => return Ok(()),
                () = overflow.cancelled() => return Err(MediaFatalError::Internal),
                _ = round_trip_timer.tick() => {
                    self.round_trip.ask(&self.negotiation.webrtc);
                    let mut fitted = self.unannounced(std::time::Instant::now()).await?;
                    self.fit_video(&mut fitted).await?;
                    send_reports(reports, attempt, fitted)?;
                }
                Some(stats) = self.round_trip.reply() => {
                    self.round_trip.deliver(&stats, attempt, reports);
                    let estimate_bps = (self.adaptation == Some(SendAdaptation::Active))
                        .then(|| self.send_rate.estimate_bps())
                        .flatten();
                    self.transport_metrics.deliver(
                        &stats,
                        std::time::Instant::now(),
                        estimate_bps,
                        attempt,
                        reports,
                    );
                }
                event = self.events.recv() => {
                    let Some(event) = event else { return Err(MediaFatalError::Internal) };
                    send_reports(reports, attempt, self.event(event).await?)?;
                    self.share_capture_state();
                }
                command = commands.recv() => {
                    let Some(command) = command else { return Ok(()) };
                    // Allow an idempotent stop even while a GStreamer promise or idle
                    // probe is waiting. Dropping the operation does not drop graph ownership.
                    let update = tokio::select! {
                        biased;
                        () = stop.cancelled() => return Ok(()),
                        result = self.command(command) => result?,
                    };
                    send_reports(reports, attempt, update)?;
                    self.share_capture_state();
                }
            }
        }
    }

    /// Tells the device tests whether the call's microphone is open, so a test reads the call's
    /// level then and opens the device itself otherwise.
    fn share_capture_state(&self) {
        if let Some(line) = &self.test_line {
            line.capture(self.mic.is_open());
        }
    }

    pub fn drain(&mut self, runtime: Option<&Handle>) -> bool {
        self.playback_offer.close();
        self.audio.silence();
        self.playback_offer.withdraw();
        self.video.revoke();
        self.camera.release();
        self.screen.release();
        self.mic.release();
        // A test reading this call's level goes back to a microphone of its own, now free.
        self.test_line = None;
        self.events.close();
        while self.events.try_recv().is_ok() {}
        if let Some(runtime) = runtime {
            runtime.block_on(self.negotiation.close());
        }
        let state = self.graph.set_state(gst::State::Null);
        self.video.drain();
        self.audio.drain();
        self.drains.clear();
        if let Some(bus) = self.graph.bus() {
            bus.unset_sync_handler();
        }
        state.is_ok()
    }
}

fn ensure_start_active(stop: &CancellationToken) -> Result<(), MediaStartError> {
    if stop.is_cancelled() {
        return Err(MediaStartError::Cancelled);
    }
    Ok(())
}

fn send_reports(
    reports: &MediaReportSink,
    attempt: CallAttemptId,
    batch: Vec<MediaReportKind>,
) -> MediaResult<()> {
    for kind in batch {
        reports
            .try_send(MediaReport { attempt, kind })
            .map_err(|_| MediaFatalError::Internal)?;
    }
    Ok(())
}

fn record_seen_csrc(seen: &mut Vec<u32>, csrc: u32) {
    if seen.contains(&csrc) {
        return;
    }
    if seen.len() == MAX_SEEN_CSRCS {
        seen.remove(0);
    }
    seen.push(csrc);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seen_csrc_window_deduplicates_and_stays_bounded() {
        let mut seen = Vec::new();
        for id in 1..=(MAX_SEEN_CSRCS as u32 + 20) {
            record_seen_csrc(&mut seen, id);
            record_seen_csrc(&mut seen, id);
        }
        assert_eq!(seen.len(), MAX_SEEN_CSRCS);
        assert_eq!(seen[0], 21);
        assert_eq!(*seen.last().unwrap(), MAX_SEEN_CSRCS as u32 + 20);
    }
}
