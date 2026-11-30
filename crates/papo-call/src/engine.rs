//! Implements the SDK lease with a bounded FIFO and separate stop signal. GStreamer state and
//! teardown live on a blocking worker, whose supervisor reports drain after the worker exits.
//! Publishing the camera is `engine/camera_publish.rs`'s. The round trip is read on a timer
//! while connected (`round_trip.rs`) and reported only when it changes; a report that finds the
//! sink full is dropped, never ending the call, and the next reading offers it again. A call with an echo reference offers
//! its output to the client's players (`local_playback.rs`) once its latency is known. When it
//! stops, it takes no more of their sound, silences its output and withdraws the offer first,
//! so the players move without waiting for the network to close, and nothing the call still
//! held is heard after they do.

use crate::{
    audio_processing::{EchoReference, Processing},
    call_input::CallInputs,
    camera::Camera,
    diagnostics,
    graph_events::{Event, connect, recalculate_latency},
    ice::IceConfig,
    local_playback::{CallOffer, LocalPlayback},
    mic::Mic,
    negotiation::{Candidate, Codec, Negotiation, ReceiveTrack, opus_caps, wait_for_rtp},
    pipeline::{Branch, MediaResult, element},
    platform::MediaDevices,
    receive_audio::ReceiveAudio,
    receive_video::ReceiveVideo,
    round_trip::{ROUND_TRIP_PERIOD, RoundTrip},
    slots::ReceiveSlots,
    test_session::{CallLineRegistration, CallLines},
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{
    CallAttemptId, CaptureState, IceServerConfig, InitialMediaSettings, MediaCommand,
    MediaFatalError, MediaReport, MediaReportKind, MediaReportSink, MediaStartError,
    MediaTransportState, MediaWarning,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::{runtime::Handle, sync::mpsc};
use tokio_util::sync::CancellationToken;

mod camera_publish;

pub(crate) const QUEUE_CAPACITY: usize = 128;

pub(crate) struct Engine {
    graph: gst::Pipeline,
    negotiation: Negotiation,
    devices: Arc<dyn MediaDevices>,
    mic: Mic,
    camera: Camera,
    audio: ReceiveAudio,
    video: ReceiveVideo,
    drains: std::collections::HashMap<gst::Pad, Branch>,
    events: mpsc::Receiver<Event>,
    overflow: CancellationToken,
    settings: InitialMediaSettings,
    camera_pending: bool,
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
    /// The microphone line offered to the device tests, with whether its microphone is open.
    test_line: Option<CallLineRegistration>,
}

impl Engine {
    pub fn new(
        devices: Arc<dyn MediaDevices>,
        slots: ReceiveSlots,
        ice: Vec<IceServerConfig>,
        settings: InitialMediaSettings,
        stop: &CancellationToken,
        devices_queued: Arc<AtomicBool>,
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
        let overflow = CancellationToken::new();
        let latency_queued = Arc::new(AtomicBool::new(false));
        connect(
            &graph,
            &peer,
            tx,
            overflow.clone(),
            Arc::clone(&latency_queued),
        )?;
        ensure_start_active(stop)?;
        let volumes = settings.volumes;
        let reference = EchoReference::new();
        let processing = Processing::new(reference.as_ref(), settings.processing);
        let mic = Mic::new(&graph, &peer, volumes.input_percent, processing)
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
            settings,
            slots,
            camera: Camera::default(),
            video: ReceiveVideo::default(),
            drains: Default::default(),
            camera_pending: false,
            codec: None,
            started,
            devices_queued,
            latency_queued,
            playback_offer,
            round_trip: RoundTrip::default(),
            test_line,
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
                _ = round_trip_timer.tick() => self.round_trip.ask(&self.negotiation.webrtc),
                Some(stats) = self.round_trip.reply() => {
                    self.round_trip.deliver(&stats, attempt, reports);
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

    async fn event(&mut self, event: Event) -> MediaResult<Vec<MediaReportKind>> {
        match event {
            Event::Report(report) => {
                if let MediaReportKind::TransportState(state) = report {
                    self.round_trip.transport(state);
                }
                // Connected: ICE and DTLS are up, so what the line sends leaves the peer.
                if matches!(
                    report,
                    MediaReportKind::TransportState(MediaTransportState::Connected)
                ) {
                    self.mic.line_flows();
                }
                return Ok(vec![report]);
            }
            Event::LatencyChanged => {
                if let Some(latency) = recalculate_latency(&self.graph, &self.latency_queued) {
                    self.playback_offer.latency(latency);
                }
            }
            Event::PadAdded(pad, _block) => match self.negotiation.track(&pad) {
                Some(ReceiveTrack::Video {
                    id,
                    route_extension,
                }) => {
                    let codec = self.codec.ok_or(MediaFatalError::UnsupportedCodec)?;
                    self.video
                        .attach(&self.graph, &pad, id, codec, route_extension)?;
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
            Event::Failure(Some(source)) if self.mic.owns_capture(&source) => {
                let mut reports = Vec::new();
                self.mic
                    .failed(&self.graph, self.devices.as_ref(), &source, &mut reports);
                return Ok(reports);
            }
            Event::Failure(Some(source)) if self.camera.owns_capture(&source) => {
                self.camera.release();
                self.settings.camera_on = false;
                self.camera_pending = true;
                let mut reports = Vec::new();
                self.update_camera(&mut reports).await?;
                reports.retain(|report| !matches!(report, MediaReportKind::CameraCapture(_)));
                reports.insert(0, MediaReportKind::CameraCapture(CaptureState::Unavailable));
                reports.insert(1, MediaReportKind::Warning(MediaWarning::CameraUnavailable));
                return Ok(reports);
            }
            Event::Failure(Some(source))
                if source != *self.graph.upcast_ref::<gst::Object>()
                    && !source.has_as_ancestor(&self.graph) => {}
            Event::Failure(_) => return Err(MediaFatalError::DeviceError),
        }
        Ok(Vec::new())
    }

    async fn command(&mut self, command: MediaCommand) -> MediaResult<Vec<MediaReportKind>> {
        let mut reports = Vec::new();
        match command {
            MediaCommand::StartNegotiation { video_codec } => {
                if self.codec.is_some() {
                    return Err(MediaFatalError::NegotiationFailed);
                }
                let codec = Codec::try_from(video_codec)?;
                self.codec = Some(codec);
                for _ in 0..self.slots.video {
                    self.negotiation.receive_line(&codec.receive_caps())?;
                }
                for _ in 0..self.slots.audio {
                    self.negotiation.receive_line(&opus_caps())?;
                }
                self.mic_capture(&mut reports);
                wait_for_rtp(&self.mic.rtp).await?;
                reports.push(self.negotiation.offer().await?);
            }
            MediaCommand::RemoteAnswer { ref sdp } | MediaCommand::RemoteOffer { ref sdp } => {
                let is_offer = matches!(command, MediaCommand::RemoteOffer { .. });
                let codec = self.codec.ok_or(MediaFatalError::NegotiationFailed)?;
                reports.extend(self.negotiation.apply_remote(sdp, is_offer, codec).await?);
                self.update_camera(&mut reports).await?;
            }
            MediaCommand::RemoteIceCandidate {
                candidate,
                sdp_mid,
                sdp_mline_index,
            } => {
                self.negotiation.candidate(Candidate {
                    text: candidate,
                    mid: sdp_mid,
                    index: sdp_mline_index,
                })?;
            }
            MediaCommand::SetSoundOff { off } => self.audio.set_sound_off(off),
            MediaCommand::SetVolumes { volumes } => {
                self.mic.set_input_volume(volumes.input_percent);
                self.audio.set_output_volume(volumes.output_percent);
            }
            MediaCommand::SetAudioProcessing { processing } => {
                let devices = self.devices.as_ref();
                self.mic
                    .set_processing(&self.graph, devices, processing, &mut reports)
                    .await;
            }
            MediaCommand::SetMuted { muted } => {
                self.settings.muted = muted;
                self.mic_capture(&mut reports);
            }
            MediaCommand::DevicesChanged => {
                // Cleared first: a change while this one is handled queues another.
                self.devices_queued.store(false, Ordering::Release);
                let speaker = self
                    .audio
                    .update_speaker(&self.graph, self.devices.as_ref())
                    .await?;
                reports.extend(speaker.fallback);
                // Before negotiation a closed microphone opens with the offer, as it always has;
                // a device change never opens it sooner.
                let closed_until_offer = self.codec.is_none() && !self.mic.is_open();
                let muted = self.settings.muted || closed_until_offer;
                let (graph, devices) = (&self.graph, self.devices.as_ref());
                let moved = speaker.moved;
                self.mic
                    .devices_changed(graph, devices, muted, moved, &mut reports)
                    .await;
            }
            MediaCommand::SetCamera { on } => {
                self.camera_pending |= self.settings.camera_on != on;
                self.settings.camera_on = on;
                if !on {
                    self.camera.release();
                }
                self.update_camera(&mut reports).await?;
            }
            MediaCommand::SetCameraFacing { facing } => {
                self.camera_pending |=
                    self.settings.camera_on && self.settings.camera_facing != facing;
                self.settings.camera_facing = facing;
                self.update_camera(&mut reports).await?;
            }
            MediaCommand::SetPlayback { target, playback } => {
                self.audio.playback(target, playback);
            }
            MediaCommand::SetAudioRoutes { revision, routes } => self.audio.route(revision, routes),
            MediaCommand::SetVideoSlotPlan { revision, slots } => {
                self.video
                    .plan(&self.graph, self.codec, revision, slots)
                    .await?;
            }
            _ => return Err(MediaFatalError::Internal),
        }
        Ok(reports)
    }

    /// Opens, keeps or closes the microphone for the mute setting and the host's device choice.
    fn mic_capture(&mut self, reports: &mut Vec<MediaReportKind>) {
        self.mic.update(
            &self.graph,
            self.devices.as_ref(),
            self.settings.muted,
            reports,
        );
    }

    /// Tells the device tests whether the call's microphone is open, so a test reads the call's
    /// level then and opens the device itself otherwise.
    fn share_capture_state(&self) {
        if let Some(line) = &self.test_line {
            line.capture(self.mic.is_open());
        }
    }

    pub fn drain(&mut self, runtime: Option<&Handle>) -> bool {
        // A test reading this call's level goes back to a microphone of its own.
        self.test_line = None;
        self.playback_offer.close();
        self.audio.silence();
        self.playback_offer.withdraw();
        self.video.revoke();
        self.camera.release();
        self.mic.release();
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
