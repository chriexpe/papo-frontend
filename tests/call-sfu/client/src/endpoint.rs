//! Drives one gateway and media lease and supplies synthetic capture and a bounded PCM output.

use super::Result;
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
use papo_api::{
    RestClient,
    gateway::{Command, Event, Gateway, KnownEvent, TrackKind},
};
use papo_call::{
    CpuVideoDestination, DeviceTests, GstreamerMediaFactory, MediaDevices, ReceiveSlots,
};
use papo_sdk::{
    AudioDeviceKind, AudioProcessing, AudioRoute, AudioSource, AudioTarget, CallAttemptId,
    CameraFacing, CameraFailure, CameraTransmission, CaptureState, FallbackReason,
    InitialMediaSettings, MediaCommand, MediaEngineFactory, MediaLease, MediaReport,
    MediaReportKind, MediaReportSink, MediaTransportState, PlaybackSettings, Publishing,
    ScreenShareEnd, ScreenSource, ScreenTransmission, SendAdaptation, Uuid, VideoCodec,
    VideoDestinationId, VideoKind, VideoRouteFence, VideoSlotBinding, VideoTarget,
};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::sync::mpsc;

type Publishers = HashMap<(Uuid, VideoKind), Arc<CpuVideoDestination>>;

/// The camera pattern that stands for papo-call's synthetic camera rather than a test colour.
pub(super) const SYNTHETIC: &str = "synthetic";
/// The synthetic camera at 720p with a busy picture, for bandwidth adaptation.
pub(super) const SYNTHETIC_HD: &str = "synthetic-hd";

struct Devices {
    tone_hz: f64,
    pattern: &'static str,
    pcm: mpsc::Sender<Vec<i16>>,
    /// The credential proof observes the state of each real source after shutdown.
    #[cfg(test)]
    microphones: Option<Arc<Mutex<Vec<gst::Element>>>>,
    /// How often the camera was opened.
    cameras_opened: Arc<AtomicUsize>,
    /// The camera opened last.
    camera: Arc<Mutex<Option<gst::Element>>>,
}

impl MediaDevices for Devices {
    fn microphone(&self) -> Option<gst::Element> {
        let microphone = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property("freq", self.tone_hz)
            .property("volume", 0.3f64)
            .build()
            .ok()?;
        #[cfg(test)]
        if let Some(opened) = &self.microphones {
            opened.lock().unwrap().push(microphone.clone());
        }
        Some(microphone)
    }

    fn camera(&self, _: CameraFacing) -> Option<gst::Element> {
        self.cameras_opened.fetch_add(1, Ordering::Relaxed);
        let camera = if self.pattern == SYNTHETIC {
            papo_call::synthetic_camera()
        } else if self.pattern == SYNTHETIC_HD {
            papo_call::synthetic_camera_with(papo_call::SyntheticCamera {
                width_px: 1280,
                height_px: 720,
                detail: papo_call::SyntheticDetail::Busy,
            })
        } else {
            gst::ElementFactory::make("videotestsrc")
                .property("is-live", true)
                .property_from_str("pattern", self.pattern)
                .build()
                .ok()
        }?;
        *self.camera.lock().unwrap_or_else(PoisonError::into_inner) = Some(camera.clone());
        Some(camera)
    }

    fn speaker(&self) -> Option<gst::Element> {
        let sender = self.pcm.clone();
        Some(
            app::AppSink::builder()
                .sync(false)
                .async_(false)
                .max_buffers(1)
                .drop(true)
                .caps(
                    &gst::Caps::builder("audio/x-raw")
                        .field("format", "S16LE")
                        .field("layout", "interleaved")
                        .field("rate", 48_000i32)
                        .field("channels", 2i32)
                        .build(),
                )
                .callbacks(
                    app::AppSinkCallbacks::builder()
                        .new_sample(move |sink| {
                            let sample =
                                sink.pull_sample().map_err(|_| gst::FlowError::Flushing)?;
                            let data = sample
                                .buffer()
                                .ok_or(gst::FlowError::Error)?
                                .map_readable()
                                .map_err(|_| gst::FlowError::Error)?;
                            let samples = data
                                .as_slice()
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]))
                                .collect();
                            let _ = sender.try_send(samples);
                            Ok(gst::FlowSuccess::Ok)
                        })
                        .build(),
                )
                .build()
                .upcast(),
        )
    }
}

/// What an endpoint waits for.
pub(super) enum Input {
    Event(Option<Event>),
    Report(MediaReport),
}

pub(super) struct Endpoint {
    gateway: Gateway,
    pub(super) lease: Box<dyn MediaLease>,
    reports: mpsc::Receiver<MediaReport>,
    pub(super) pcm: mpsc::Receiver<Vec<i16>>,
    channel: String,
    peer: Option<String>,
    pub(super) codec: Option<VideoCodec>,
    pub(super) connected: bool,
    pub(super) answer_count: u32,
    pub(super) route_revision: u64,
    /// The newest video slot plan sent to the engine (revision-free) and the revision it went
    /// with: the server's revisions and local rebinds share this one increasing count.
    video_plan: (u64, Vec<VideoSlotBinding>),
    /// Destinations replaced so far, for each replacement's own id.
    #[cfg(feature = "rune-proof")]
    replaced: u64,
    pub(super) audio_revision: u64,
    pub(super) video: Publishers,
    pub(super) rejected_subscriptions: u32,
    pub(super) publisher_tracks: HashMap<(Uuid, VideoKind), (String, Option<u32>)>,
    fallbacks: HashMap<AudioDeviceKind, Option<FallbackReason>>,
    /// How many `MicCapture(Active)` reports the engine sent: every reopen sends one, and so do
    /// updates that keep the microphone as it is.
    pub(super) active_reports: u32,
    /// The round trip the engine last reported, in milliseconds.
    pub(super) round_trip_ms: Option<u32>,
    /// The settings' device tests, aware of this call.
    pub(super) device_tests: DeviceTests,
    /// The last camera request sent.
    camera_request: u64,
    /// The camera state the engine last reported.
    pub(super) camera_capture: CaptureState,
    /// Whether the published camera is sent now, as the engine last said.
    pub(super) camera_transmission: Option<CameraTransmission>,
    /// Whether the engine adapts what it sends, once it said.
    pub(super) send_adaptation: Option<SendAdaptation>,
    /// The last statistics window's measurements.
    pub(super) connection_metrics: Option<papo_sdk::ConnectionMetrics>,
    /// The camera failures the engine reported, in order.
    pub(super) camera_failures: Vec<CameraFailure>,
    /// Offers the engine made.
    pub(super) offers: u32,
    /// How many m-lines each offer had, in order.
    pub(super) offer_lines: Vec<usize>,
    /// How often the camera was opened, when the endpoint's own devices are in use.
    pub(super) cameras_opened: Arc<AtomicUsize>,
    /// The camera opened last, when the endpoint's own devices are in use.
    pub(super) camera: Arc<Mutex<Option<gst::Element>>>,
    /// Each participant's `camera_on`, as the server last published it.
    pub(super) cameras_on: HashMap<Uuid, bool>,
    /// Each participant's `screen_audio`, as the server last published it.
    pub(super) screen_audio_on: HashMap<Uuid, bool>,
    /// The audio routes the server last sent.
    pub(super) audio_routes: Vec<AudioRoute>,
    /// Each participant's `screen_sharing`, as the server last published it.
    pub(super) screens_on: HashMap<Uuid, bool>,
    /// What the server has heard this endpoint publishes.
    heard: Publishing,
    /// The last screen share request sent.
    screen_request: u64,
    /// Whether the shared screen is sent now, as the engine last said.
    pub(super) screen_transmission: Option<ScreenTransmission>,
    /// How each share the engine ended ended, in order.
    pub(super) screen_ends: Vec<ScreenShareEnd>,
    /// This endpoint's own user, once known (`known_as`).
    me: Option<Uuid>,
}

impl Endpoint {
    pub(super) async fn join(
        rest: &RestClient,
        channel: &str,
        tone_hz: f64,
        pattern: &'static str,
    ) -> Result<Self> {
        let me = whoami(rest).await?;
        Ok(
            Self::rejoin(Gateway::connect(rest).await?, channel, tone_hz, pattern)
                .await?
                .known_as(me),
        )
    }

    /// This endpoint is user `me`: the server's announcements of its own camera reach the
    /// engine, as the SDK forwards them, so a publication counts as received. Without it (the
    /// audio-only proofs' `rejoin_with`) a camera fails once its announcement deadline passes.
    pub(super) fn known_as(mut self, me: Uuid) -> Self {
        self.me = Some(me);
        self
    }

    /// This endpoint's own user, once known.
    pub(super) fn me(&self) -> Option<Uuid> {
        self.me
    }

    pub(super) async fn rejoin(
        gateway: Gateway,
        channel: &str,
        tone_hz: f64,
        pattern: &'static str,
    ) -> Result<Self> {
        let (pcm_tx, pcm) = mpsc::channel(32);
        let cameras_opened = Arc::new(AtomicUsize::new(0));
        let camera = Arc::new(Mutex::new(None));
        let devices = Arc::new(Devices {
            pattern,
            tone_hz,
            pcm: pcm_tx,
            #[cfg(test)]
            microphones: None,
            cameras_opened: Arc::clone(&cameras_opened),
            camera: Arc::clone(&camera),
        });
        // The synthetic microphone is a steady tone, which noise suppression would take for
        // noise; the tone checks measure the call, not the processing (`echo_proof.rs` does).
        let settings = InitialMediaSettings {
            processing: AudioProcessing::OFF,
            ..InitialMediaSettings::default()
        };
        let mut endpoint = Self::rejoin_with(gateway, channel, devices, settings).await?;
        endpoint.pcm = pcm;
        endpoint.cameras_opened = cameras_opened;
        endpoint.camera = camera;
        Ok(endpoint)
    }

    /// Joins with the host's own `devices` and starting `settings`; nothing reaches `pcm`.
    pub(super) async fn rejoin_with(
        mut gateway: Gateway,
        channel: &str,
        devices: Arc<dyn MediaDevices>,
        settings: InitialMediaSettings,
    ) -> Result<Self> {
        let (sink, reports) = MediaReportSink::channel(256);
        let (_, pcm) = mpsc::channel(1);
        let factory = GstreamerMediaFactory::new(devices, ReceiveSlots::default());
        let lease = factory
            .start(CallAttemptId::from_raw(1), Vec::new(), settings, sink)
            .await?;
        let device_tests = factory.device_tests();
        gateway
            .send(&Command::VoiceJoin {
                channel_id: channel.into(),
            })
            .await?;
        Ok(Self {
            gateway,
            channel: channel.into(),
            lease,
            reports,
            pcm,
            connected: false,
            peer: None,
            codec: None,
            answer_count: 0,
            route_revision: 0,
            video_plan: (0, Vec::new()),
            #[cfg(feature = "rune-proof")]
            replaced: 0,
            audio_revision: 0,
            video: HashMap::new(),
            rejected_subscriptions: 0,
            publisher_tracks: HashMap::new(),
            fallbacks: HashMap::new(),
            active_reports: 0,
            round_trip_ms: None,
            device_tests,
            camera_request: 0,
            camera_capture: CaptureState::Inactive,
            camera_transmission: None,
            send_adaptation: None,
            connection_metrics: None,
            camera_failures: Vec::new(),
            offers: 0,
            offer_lines: Vec::new(),
            cameras_opened: Arc::new(AtomicUsize::new(0)),
            camera: Arc::new(Mutex::new(None)),
            cameras_on: HashMap::new(),
            screen_audio_on: HashMap::new(),
            audio_routes: Vec::new(),
            screens_on: HashMap::new(),
            heard: Publishing::default(),
            screen_request: 0,
            screen_transmission: None,
            screen_ends: Vec::new(),
            me: None,
        })
    }

    pub(super) async fn step(&mut self) -> Result {
        let input = self.input().await?;
        self.handle(input).await
    }

    /// Waits for the next server event or engine report. Only this waits, so a proof driving
    /// several participants can race it without losing one half-handled (`handle` does that).
    pub(super) async fn input(&mut self) -> Result<Input> {
        tokio::select! {
            event = self.gateway.next() => Ok(Input::Event(event?)),
            report = self.reports.recv() => {
                Ok(Input::Report(report.ok_or("media report stream closed")?))
            }
        }
    }

    /// Hands a server event to the engine, or an engine report to the server.
    pub(super) async fn handle(&mut self, input: Input) -> Result {
        match input {
            Input::Event(Some(Event::Known(event))) => self.receive(event).await?,
            Input::Event(_) => {}
            Input::Report(report) => {
                for command in self.report(report.kind)? {
                    self.gateway.send(&command).await?;
                }
            }
        }
        Ok(())
    }

    /// The fallback the engine last reported for `device`, if it reported one: `Some(None)`
    /// once the choice is back in use.
    pub(super) fn fallback(&self, device: AudioDeviceKind) -> Option<Option<FallbackReason>> {
        self.fallbacks.get(&device).copied()
    }

    fn report(&mut self, report: MediaReportKind) -> Result<Vec<Command>> {
        let channel_id = self.channel.clone();
        let command = match report {
            MediaReportKind::LocalOffer { sdp, publishing } => {
                self.offers += 1;
                self.offer_lines
                    .push(sdp.lines().filter(|line| line.starts_with("m=")).count());
                if self.answer_count == 0 {
                    assert_eq!(sdp.lines().filter(|l| l.starts_with("m=video ")).count(), 6);
                    // The microphone, then eight microphone and two share-sound slots.
                    assert_eq!(
                        sdp.lines().filter(|l| l.starts_with("m=audio ")).count(),
                        11
                    );
                    assert_eq!(
                        sdp.lines()
                            .find(|l| l.starts_with("m="))
                            .and_then(|line| line.split_whitespace().next()),
                        Some("m=audio")
                    );
                    assert!(sdp.contains("urn:ietf:params:rtp-hdrext:ssrc-audio-level"));
                }
                // As the SDK does: the server hears what the offer publishes just ahead of it.
                let mut commands = self.intents(publishing);
                commands.push(Command::VoiceOffer { channel_id, sdp });
                return Ok(commands);
            }
            MediaReportKind::LocalAnswer { sdp } => Command::VoiceAnswer { channel_id, sdp },
            MediaReportKind::LocalIceCandidate {
                candidate,
                sdp_mid,
                sdp_mline_index,
            } => Command::VoiceIceCandidate {
                channel_id,
                candidate,
                sdp_mid,
                sdp_mline_index,
            },
            MediaReportKind::TransportState(MediaTransportState::Connected) => {
                self.connected = true;
                return Ok(Vec::new());
            }
            MediaReportKind::MicCapture(CaptureState::Active) => {
                self.active_reports += 1;
                return Ok(Vec::new());
            }
            MediaReportKind::DeviceFallback { device, reason } => {
                self.fallbacks.insert(device, reason);
                return Ok(Vec::new());
            }
            MediaReportKind::CameraCapture(state) => {
                self.camera_capture = state;
                return Ok(Vec::new());
            }
            MediaReportKind::CameraFailed { failure, .. } => {
                self.camera_failures.push(failure);
                return Ok(Vec::new());
            }
            MediaReportKind::ScreenTransmission {
                transmission,
                request,
            } => {
                // As the SDK: only the current share's.
                if request == self.screen_request {
                    self.screen_transmission = Some(transmission);
                }
                return Ok(Vec::new());
            }
            MediaReportKind::ScreenShareEnded { end, .. } => {
                self.screen_ends.push(end);
                return Ok(Vec::new());
            }
            MediaReportKind::CameraTransmission(transmission) => {
                self.camera_transmission = Some(transmission);
                return Ok(Vec::new());
            }
            MediaReportKind::SendAdaptation(adaptation) => {
                self.send_adaptation = Some(adaptation);
                return Ok(Vec::new());
            }
            MediaReportKind::RoundTrip { round_trip_ms } => {
                self.round_trip_ms = Some(round_trip_ms);
                return Ok(Vec::new());
            }
            MediaReportKind::ConnectionMetrics(metrics) => {
                self.connection_metrics = Some(metrics);
                return Ok(Vec::new());
            }
            MediaReportKind::Fatal(error) => return Err(format!("media fatal: {error:?}").into()),
            _ => return Ok(Vec::new()),
        };
        Ok(vec![command])
    }

    async fn receive(&mut self, event: KnownEvent) -> Result {
        let command = match event {
            KnownEvent::VoiceJoined(event) => {
                for member in &event.members {
                    self.screen_audio_on
                        .insert(member.user_id.parse()?, member.screen_audio);
                }
                let codec = VideoCodec::from_wire(&event.video_codec);
                self.codec = Some(codec);
                self.peer = Some(event.peer_id);
                MediaCommand::StartNegotiation { video_codec: codec }
            }
            KnownEvent::VoiceAnswer(event) if self.is_peer(&event.peer_id) => {
                self.answer_count += 1;
                MediaCommand::RemoteAnswer { sdp: event.sdp }
            }
            KnownEvent::VoiceOffer(event) if self.is_peer(&event.peer_id) => {
                MediaCommand::RemoteOffer { sdp: event.sdp }
            }
            KnownEvent::VoiceICECandidate(event) if self.is_peer(&event.peer_id) => {
                MediaCommand::RemoteIceCandidate {
                    candidate: event.candidate,
                    sdp_mid: event.sdp_mid,
                    sdp_mline_index: event.sdp_mline_index,
                }
            }
            KnownEvent::VoiceAudioRoutes(event) if self.is_peer(&event.peer_id) => {
                self.audio_revision = event.revision;
                let routes = event
                    .routes
                    .into_iter()
                    .map(|route| {
                        Ok(AudioRoute {
                            source: AudioSource::from_wire(&route.kind)
                                .ok_or("unknown audio route kind")?,
                            track_id: route.track_id,
                            user: route.user_id.parse()?,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                self.audio_routes.clone_from(&routes);
                MediaCommand::SetAudioRoutes {
                    revision: event.revision,
                    routes,
                }
            }
            KnownEvent::VoiceVideoRoutes(event)
                if self.is_peer(&event.peer_id) && event.revision > self.route_revision =>
            {
                self.route_revision = event.revision;
                self.publisher_tracks.clear();
                let slots = event
                    .routes
                    .into_iter()
                    .map(|route| {
                        let participant = route.user_id.parse()?;
                        let kind =
                            VideoKind::from_wire(&route.kind).ok_or("unexpected video kind")?;
                        self.publisher_tracks.insert(
                            (participant, kind),
                            (route.track_id.clone(), route.rtp_route_id),
                        );
                        Ok(VideoSlotBinding {
                            track_id: route.track_id,
                            participant,
                            kind,
                            fence: route
                                .rtp_route_id
                                .filter(|&id| id != 0)
                                .map(|assignment_id| VideoRouteFence { assignment_id }),
                            // Filled from `video` as the plan is sent.
                            destination: None,
                        })
                    })
                    .collect::<Result<_>>()?;
                return self.send_video_plan(slots);
            }
            KnownEvent::VoiceStateUpdate(event) => {
                let user: Uuid = event.user_id.parse()?;
                self.screen_audio_on.insert(user, event.screen_audio);
                let before = self.cameras_on.insert(user, event.camera_on);
                if Some(user) == self.me && before != Some(event.camera_on) {
                    self.lease.send(MediaCommand::CameraAnnounced {
                        announced: event.camera_on,
                    })?;
                }
                let before = self.screens_on.insert(user, event.screen_sharing);
                if Some(user) == self.me && before != Some(event.screen_sharing) {
                    self.lease.send(MediaCommand::ScreenAnnounced {
                        announced: event.screen_sharing,
                    })?;
                }
                return Ok(());
            }
            KnownEvent::Error(event) if event.code.as_deref() == Some("voice-not-found") => {
                self.rejected_subscriptions += 1;
                return Ok(());
            }
            KnownEvent::Error(event)
                if event
                    .code
                    .as_deref()
                    .is_some_and(|code| code.starts_with("voice-")) =>
            {
                return Err(format!("backend rejected voice operation ({:?})", event.code).into());
            }
            _ => return Ok(()),
        };
        self.lease.send(command)?;
        Ok(())
    }

    /// Sends `slots` (destinations filled from `video`) as the engine's next plan.
    fn send_video_plan(&mut self, slots: Vec<VideoSlotBinding>) -> Result {
        let revision = self.video_plan.0 + 1;
        let slots: Vec<VideoSlotBinding> = slots
            .into_iter()
            .map(|mut slot| {
                slot.destination = self
                    .video
                    .get(&(slot.participant, slot.kind))
                    .cloned()
                    .map(|dest| dest as Arc<_>);
                slot
            })
            .collect();
        self.video_plan = (revision, slots.clone());
        self.lease
            .send(MediaCommand::SetVideoSlotPlan { revision, slots })?;
        Ok(())
    }

    #[cfg(feature = "rune-proof")]
    /// Binds a new destination to `(who, kind)` in place of the old one, as a host replacing
    /// its presenter does, and returns it; the old one is revoked.
    pub(super) fn replace_destination(
        &mut self,
        who: Uuid,
        kind: VideoKind,
    ) -> Result<Arc<CpuVideoDestination>> {
        self.replaced += 1;
        let id = VideoDestinationId::from_raw(1_000 + self.replaced);
        let fresh = Arc::new(CpuVideoDestination::new(
            id,
            VideoTarget {
                participant: who,
                kind,
            },
        ));
        if let Some(old) = self.video.insert((who, kind), Arc::clone(&fresh)) {
            papo_sdk::VideoDestination::revoke(old.as_ref());
        }
        let slots = self.video_plan.1.clone();
        self.send_video_plan(slots)?;
        Ok(fresh)
    }

    fn is_peer(&self, peer: &str) -> bool {
        self.peer.as_deref() == Some(peer)
    }

    pub(super) async fn camera_on(&mut self) -> Result {
        self.camera(true).await
    }

    /// Turns the camera on or off, as the SDK does: the engine now, the server with the offer
    /// that publishes or stops it.
    pub(super) async fn camera(&mut self, on: bool) -> Result {
        self.camera_request += 1;
        self.lease.send(MediaCommand::SetCamera {
            on,
            request: self.camera_request,
        })?;
        Ok(())
    }

    /// Shares `source`, or stops sharing, as the SDK does: the engine now, the server with the
    /// offer that publishes or stops it.
    pub(super) fn screen(&mut self, source: Option<Arc<dyn ScreenSource>>) -> Result {
        self.screen_request += 1;
        // As the SDK: each request is starting until the engine says otherwise.
        self.screen_transmission = None;
        self.lease.send(MediaCommand::SetScreenShare {
            source,
            request: self.screen_request,
        })?;
        Ok(())
    }

    /// What of `publishing` the server hasn't heard, as the SDK tells it ahead of an offer.
    fn intents(&mut self, publishing: Publishing) -> Vec<Command> {
        let heard = std::mem::replace(&mut self.heard, publishing);
        let channel_id = self.channel.clone();
        let mut commands = Vec::new();
        if heard.camera != publishing.camera {
            commands.push(Command::VoiceCamera {
                channel_id: channel_id.clone(),
                on: publishing.camera,
            });
        }
        match (heard.screen, publishing.screen) {
            (false, true) => commands.push(Command::ScreenShareStart { channel_id }),
            (true, false) => commands.push(Command::ScreenShareStop { channel_id }),
            _ => {}
        }
        commands
    }

    /// Shows the local camera in `destination`, or stops.
    pub(super) fn preview(&self, destination: Option<&Arc<CpuVideoDestination>>) -> Result {
        self.lease.send(MediaCommand::SetLocalPreview {
            destination: destination.map(|destination| Arc::clone(destination) as Arc<_>),
        })?;
        Ok(())
    }

    pub(super) fn cameras_opened(&self) -> usize {
        self.cameras_opened.load(Ordering::Relaxed)
    }

    pub(super) async fn mute(&mut self, muted: bool) -> Result {
        self.gateway
            .send(&Command::VoiceMute {
                channel_id: self.channel.clone(),
                muted,
            })
            .await?;
        self.lease.send(MediaCommand::SetMuted { muted })?;
        Ok(())
    }

    pub(super) async fn interest(&mut self, who: Uuid, kind: VideoKind, on: bool) -> Result {
        let wire_kind = if kind == VideoKind::Screen {
            TrackKind::Screen
        } else {
            TrackKind::Video
        };
        let channel_id = self.channel.clone();
        let publisher_id = who.to_string();
        let command = if on {
            let id = VideoDestinationId::from_raw(u64::try_from(self.video.len())? + 1);
            self.video.entry((who, kind)).or_insert_with(|| {
                Arc::new(CpuVideoDestination::new(
                    id,
                    VideoTarget {
                        participant: who,
                        kind,
                    },
                ))
            });
            Command::TrackSubscribe {
                channel_id,
                publisher_id,
                kind: wire_kind,
            }
        } else {
            Command::TrackUnsubscribe {
                channel_id,
                publisher_id,
                kind: wire_kind,
            }
        };
        self.gateway.send(&command).await?;
        Ok(())
    }

    /// Asks for `who`'s share's sound, or stops.
    pub(super) async fn screen_audio(&mut self, who: Uuid, on: bool) -> Result {
        let channel_id = self.channel.clone();
        let publisher_id = who.to_string();
        let kind = TrackKind::ScreenAudio;
        let command = if on {
            Command::TrackSubscribe {
                channel_id,
                publisher_id,
                kind,
            }
        } else {
            Command::TrackUnsubscribe {
                channel_id,
                publisher_id,
                kind,
            }
        };
        self.gateway.send(&command).await?;
        Ok(())
    }

    /// Plays `target` at `playback`, as a person's menu does.
    pub(super) fn playback(&self, target: AudioTarget, playback: PlaybackSettings) -> Result {
        self.lease
            .send(MediaCommand::SetPlayback { target, playback })?;
        Ok(())
    }

    pub(super) async fn leave(self) -> Result {
        self.leave_open().await?.close().await?;
        Ok(())
    }

    pub(super) async fn leave_open(mut self) -> Result<Gateway> {
        self.gateway
            .send(&Command::VoiceLeave {
                channel_id: self.channel.clone(),
            })
            .await?;
        self.lease.stop();
        while let Some(report) = self.reports.recv().await {
            if matches!(report.kind, MediaReportKind::Drained) {
                return Ok(self.gateway);
            }
        }
        Err("media stopped without drain".into())
    }
}

/// The signed-in user of `rest`.
pub(super) async fn whoami(rest: &RestClient) -> Result<Uuid> {
    Ok(rest
        .whoami()
        .await?
        .id
        .ok_or("user identity missing")?
        .parse()?)
}

#[cfg(test)]
#[path = "endpoint/renewal.rs"]
mod renewal;
