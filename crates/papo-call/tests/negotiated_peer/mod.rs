//! In-process WebRTC peer and negotiated call harness for `negotiated_local_playback.rs`:
//! negotiates SDP, ICE and DTLS/SRTP between a `papo-call` lease (with `webrtcdsp`,
//! `webrtcechoprobe` and `LocalPlayback`) and a local `webrtcbin` peer sending a 1300 Hz Opus
//! voice track, records speaker PCM, and checks orthogonal 400 Hz-spaced multiples of 100 Hz
//! (500, 900, 1300 Hz).

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_sdp as sdp;
use gstreamer_webrtc as rtc;
use papo_call::{GstreamerMediaFactory, LocalPlayback, MediaDevices, ReceiveSlots};
use papo_sdk::{
    AudioProcessing, AudioRoute, AudioSource, CallAttemptId, InitialMediaSettings, MediaCommand,
    MediaEngineFactory, MediaLease, MediaReportKind, MediaReportSink, MediaTransportState, Uuid,
    VideoCodec,
};
use std::{
    f64::consts::TAU,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc;

pub(crate) const RATE: usize = 48_000;
pub(crate) const FAR_HZ: f64 = 1_300.0;
pub(crate) const WINDOW_SAMPLES: usize = RATE / 10; // 100 ms: exact cycles for 100 Hz multiples

pub(crate) fn webrtcdsp_here() -> bool {
    papo_call::init_gstreamer().unwrap();
    let here = papo_call::audio_processing_available();
    if !here {
        eprintln!("not run: webrtcdsp is not installed");
    }
    here
}

#[derive(Default)]
struct SpeakerCapture {
    samples: Vec<f64>,
    played_ns: u64,
    last_at: Option<gst::ClockTime>,
    max_gap_ns: u64,
}

#[derive(Default)]
pub(crate) struct Host {
    capture: Arc<Mutex<SpeakerCapture>>,
}

impl Host {
    pub(crate) fn clear(&self) {
        let mut cap = self.capture.lock().unwrap();
        cap.samples.clear();
        cap.played_ns = 0;
        cap.last_at = None;
        cap.max_gap_ns = 0;
    }

    pub(crate) fn snapshot(&self) -> (Vec<f64>, Duration, Duration) {
        let cap = self.capture.lock().unwrap();
        (
            cap.samples.clone(),
            Duration::from_nanos(cap.played_ns),
            Duration::from_nanos(cap.max_gap_ns),
        )
    }
}

impl MediaDevices for Host {
    fn microphone(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property_from_str("wave", "silence")
            .build()
            .ok()
    }

    fn speaker(&self) -> Option<gst::Element> {
        let sink = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .property("signal-handoffs", true)
            .build()
            .ok()?;
        let capture = Arc::clone(&self.capture);
        sink.connect("handoff", false, move |args| {
            let at = gst::SystemClock::obtain().time();
            let buffer = args[1].get::<gst::Buffer>().ok()?;
            let map = buffer.map_readable().ok()?;
            let mut cap = capture.lock().unwrap();
            if let Some(prev) = cap.last_at {
                cap.max_gap_ns = cap.max_gap_ns.max(at.saturating_sub(prev).nseconds());
            }
            cap.last_at = Some(at);
            cap.played_ns += buffer.duration().map_or(0, gst::ClockTime::nseconds);
            for [l0, l1, r0, r1] in map.as_chunks::<4>().0 {
                let left = f64::from(i16::from_le_bytes([*l0, *l1]));
                let right = f64::from(i16::from_le_bytes([*r0, *r1]));
                cap.samples.push(0.5 * (left + right));
            }
            None
        });
        Some(sink)
    }
}

/// Single-bin DFT peak amplitude for `hz` over `window`.
pub(crate) fn tone_amplitude(window: &[f64], hz: f64) -> f64 {
    let n = window.len() as f64;
    let step = TAU * hz / RATE as f64;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &sample) in window.iter().enumerate() {
        let angle = step * i as f64;
        re += sample * angle.cos();
        im -= sample * angle.sin();
    }
    2.0 * (re * re + im * im).sqrt() / n
}

/// Asserts that every 100 ms window hears every frequency in `present` well above its unused
/// flanking bins (`hz ± 200`), and none in `absent`.
pub(crate) fn assert_windows(
    label: &str,
    samples: &[f64],
    min_windows: usize,
    present: &[f64],
    absent: &[f64],
) {
    let (windows, _) = samples.as_chunks::<WINDOW_SAMPLES>();
    assert!(
        windows.len() >= min_windows,
        "{label}: expected at least {min_windows} windows, got {}",
        windows.len()
    );
    for (idx, window) in windows.iter().enumerate() {
        for &hz in present {
            let level = tone_amplitude(window, hz);
            let flank = tone_amplitude(window, hz - 200.0).max(tone_amplitude(window, hz + 200.0));
            assert!(
                level > 1_000.0 && level > flank * 4.0,
                "{label} window {idx}: expected {hz} Hz present, got level={level:.1}, flank={flank:.1}"
            );
        }
        for &hz in absent {
            let level = tone_amplitude(window, hz);
            assert!(
                level < 400.0,
                "{label} window {idx}: expected {hz} Hz absent, got level={level:.1}"
            );
        }
    }
}

pub(crate) async fn wait_for_tone(host: &Host, hz: f64) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        let (samples, _, _) = host.snapshot();
        if samples.len() >= WINDOW_SAMPLES {
            let tail = &samples[samples.len() - WINDOW_SAMPLES..];
            if tone_amplitude(tail, hz) > 1_000.0 {
                return;
            }
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never heard {hz} Hz on the negotiated call's speaker");
}

struct RemotePeer {
    pipeline: gst::Pipeline,
    webrtc: gst::Element,
    ice_rx: mpsc::UnboundedReceiver<(u32, String)>,
}

impl RemotePeer {
    async fn answer(offer_sdp: &str) -> (Self, String) {
        let pipeline = gst::Pipeline::new();
        let webrtc = gst::ElementFactory::make("webrtcbin")
            .property_from_str("bundle-policy", "max-bundle")
            .build()
            .unwrap();
        pipeline.add(&webrtc).unwrap();

        let (ice_tx, ice_rx) = mpsc::unbounded_channel();
        webrtc.connect("on-ice-candidate", false, move |values| {
            let mline = values[1].get::<u32>().unwrap();
            let candidate = values[2].get::<String>().unwrap();
            let _ = ice_tx.send((mline, candidate));
            None
        });
        let weak = pipeline.downgrade();
        webrtc.connect_pad_added(move |_, pad| {
            if pad.direction() != gst::PadDirection::Src {
                return;
            }
            let Some(pipeline) = weak.upgrade() else {
                return;
            };
            let sink = gst::ElementFactory::make("fakesink")
                .property("sync", false)
                .property("async", false)
                .build()
                .unwrap();
            pipeline.add(&sink).unwrap();
            sink.sync_state_with_parent().unwrap();
            let _ = pad.link(&sink.static_pad("sink").unwrap());
        });

        pipeline.set_state(gst::State::Ready).unwrap();
        let offer_msg = sdp::SDPMessage::parse_buffer(offer_sdp.as_bytes()).unwrap();
        let offer = rtc::WebRTCSessionDescription::new(rtc::WebRTCSDPType::Offer, offer_msg);
        // The negotiated fixture receives the call's microphone on m-line 0 and
        // sends its tone on m-line 1. Configure both before installing the offer so
        // neither depends on when the installed webrtcbin creates remote transceivers.
        let opus = gst::Caps::builder("application/x-rtp")
            .field("media", "audio")
            .field("encoding-name", "OPUS")
            .field("payload", 111_i32)
            .field("clock-rate", 48_000_i32)
            .build();
        webrtc.emit_by_name::<rtc::WebRTCRTPTransceiver>(
            "add-transceiver",
            &[&rtc::WebRTCRTPTransceiverDirection::Recvonly, &opus],
        );
        let sink_pad = webrtc
            .request_pad_simple("sink_1")
            .expect("sender on m-line 1");
        let transceiver = sink_pad.property::<rtc::WebRTCRTPTransceiver>("transceiver");
        transceiver.set_codec_preferences(Some(&opus));
        transceiver.set_direction(rtc::WebRTCRTPTransceiverDirection::Sendonly);
        run_promise(|promise| {
            webrtc.emit_by_name::<()>("set-remote-description", &[&offer, promise]);
        })
        .await;

        let src = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property_from_str("wave", "sine")
            .property("freq", FAR_HZ)
            .property("volume", 0.25_f64)
            .build()
            .unwrap();
        let conv = gst::ElementFactory::make("audioconvert").build().unwrap();
        let resamp = gst::ElementFactory::make("audioresample").build().unwrap();
        let enc = gst::ElementFactory::make("opusenc")
            .property("bitrate", 48_000_i32)
            .build()
            .unwrap();
        let pay = gst::ElementFactory::make("rtpopuspay")
            .property("pt", 111_u32)
            .build()
            .unwrap();
        let capsfilter = gst::ElementFactory::make("capsfilter")
            .property("caps", &opus)
            .build()
            .unwrap();
        pipeline
            .add_many([&src, &conv, &resamp, &enc, &pay, &capsfilter])
            .unwrap();
        gst::Element::link_many([&src, &conv, &resamp, &enc, &pay, &capsfilter]).unwrap();
        capsfilter
            .static_pad("src")
            .unwrap()
            .link(&sink_pad)
            .unwrap();

        pipeline.set_state(gst::State::Playing).unwrap();
        for _ in 0..200 {
            if sink_pad.current_caps().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            sink_pad.current_caps().is_some(),
            "peer RTP caps negotiated"
        );

        let reply = run_promise(|promise| {
            webrtc.emit_by_name::<()>("create-answer", &[&None::<gst::Structure>, promise]);
        })
        .await
        .expect("create-answer structure");
        let answer = reply
            .get::<rtc::WebRTCSessionDescription>("answer")
            .unwrap();
        run_promise(|promise| {
            webrtc.emit_by_name::<()>("set-local-description", &[&answer, promise]);
        })
        .await;
        let raw_sdp = answer.sdp().as_text().unwrap();
        let answer_sdp = inject_audio_msid(&raw_sdp, 1, "papo", "papo-audio-0");
        (
            Self {
                pipeline,
                webrtc,
                ice_rx,
            },
            answer_sdp,
        )
    }

    fn add_ice(&self, mline: u32, candidate: &str) {
        self.webrtc
            .emit_by_name::<()>("add-ice-candidate", &[&mline, &candidate]);
    }
}

impl Drop for RemotePeer {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

fn inject_audio_msid(sdp_text: &str, target_mline: usize, stream: &str, track: &str) -> String {
    let mut out = String::with_capacity(sdp_text.len() + 64);
    let mut mline: Option<usize> = None;
    let mut inserted = false;
    for line in sdp_text.split("\r\n") {
        if line.is_empty() {
            continue;
        }
        if line.starts_with("m=") {
            if mline == Some(target_mline) && !inserted {
                out.push_str(&format!("a=msid:{stream} {track}\r\n"));
                inserted = true;
            }
            mline = Some(mline.map_or(0, |n| n + 1));
        }
        if mline == Some(target_mline) && line.starts_with("a=msid:") {
            continue;
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    if mline == Some(target_mline) && !inserted {
        out.push_str(&format!("a=msid:{stream} {track}\r\n"));
    }
    out
}

async fn run_promise(fire: impl FnOnce(&gst::Promise)) -> Option<gst::Structure> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let tx = Mutex::new(Some(tx));
    let promise = gst::Promise::with_change_func(move |reply| {
        let structure = reply.ok().flatten().map(ToOwned::to_owned);
        if let Some(tx) = tx.lock().unwrap().take() {
            let _ = tx.send(structure);
        }
    });
    fire(&promise);
    tokio::time::timeout(Duration::from_secs(5), rx)
        .await
        .expect("WebRTC promise timed out")
        .expect("WebRTC promise dropped")
}

pub(crate) struct NegotiatedCall {
    pub(crate) lease: Box<dyn MediaLease>,
    pub(crate) reports: mpsc::Receiver<papo_sdk::MediaReport>,
    peer: RemotePeer,
}

impl NegotiatedCall {
    pub(crate) async fn start(host: &Arc<Host>, local: &LocalPlayback) -> Self {
        let factory = GstreamerMediaFactory::new(
            Arc::clone(host) as Arc<dyn MediaDevices>,
            ReceiveSlots {
                video: 0,
                audio: 1,
                screen_audio: 0,
            },
        )
        .with_local_playback(local.clone());
        let settings = InitialMediaSettings {
            // The level these proofs were measured at.
            processing: AudioProcessing {
                noise_suppression_level: papo_sdk::NoiseSuppressionLevel::Moderate,
                ..AudioProcessing::default()
            },
            ..InitialMediaSettings::default()
        };
        let call = Self::start_with_factory(&factory, settings).await;
        for _ in 0..200 {
            if local.route().through_call() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            local.route().through_call(),
            "negotiated call offered LocalPlayback"
        );
        call
    }

    pub(crate) async fn start_with_factory(
        factory: &GstreamerMediaFactory,
        settings: InitialMediaSettings,
    ) -> Self {
        let (sink, mut reports) = MediaReportSink::channel(256);
        let lease = factory
            .start(CallAttemptId::from_raw(1), vec![], settings, sink)
            .await
            .unwrap();
        lease
            .send(MediaCommand::StartNegotiation {
                video_codec: VideoCodec::Vp8,
            })
            .unwrap();
        let offer_sdp = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let report = reports.recv().await.expect("reports open");
                if let MediaReportKind::LocalOffer { sdp, .. } = report.kind {
                    return sdp;
                }
            }
        })
        .await
        .expect("LocalOffer in time");

        let (mut peer, answer_sdp) = RemotePeer::answer(&offer_sdp).await;
        lease
            .send(MediaCommand::RemoteAnswer { sdp: answer_sdp })
            .unwrap();

        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        let mut connected = false;
        while !connected {
            let wait = deadline
                .checked_duration_since(tokio::time::Instant::now())
                .expect("WebRTC ICE/DTLS connected in time");
            tokio::select! {
                _ = tokio::time::sleep(wait) => panic!("timed out waiting for Connected"),
                Some(report) = reports.recv() => match report.kind {
                    MediaReportKind::LocalIceCandidate {
                        candidate,
                        sdp_mid,
                        sdp_mline_index,
                    } => {
                        let idx = sdp_mline_index
                            .and_then(|v| u32::try_from(v).ok())
                            .or_else(|| sdp_mid.as_deref().and_then(|m| m.parse().ok()))
                            .unwrap_or(0);
                        peer.add_ice(idx, &candidate);
                    }
                    MediaReportKind::TransportState(MediaTransportState::Connected) => {
                        connected = true;
                    }
                    MediaReportKind::Fatal(err) => panic!("call failed: {err:?}"),
                    _ => {}
                },
                Some((mline, candidate)) = peer.ice_rx.recv() => {
                    if !candidate.trim().is_empty() {
                        let _ = lease.send(MediaCommand::RemoteIceCandidate {
                            candidate,
                            sdp_mid: None,
                            sdp_mline_index: Some(i64::from(mline)),
                        });
                    }
                }
            }
        }
        lease
            .send(MediaCommand::SetAudioRoutes {
                revision: 1,
                routes: vec![AudioRoute {
                    track_id: "papo-audio-0".to_owned(),
                    user: Uuid::from_u128(2),
                    source: AudioSource::Microphone,
                }],
            })
            .unwrap();
        Self {
            lease,
            reports,
            peer,
        }
    }

    pub(crate) async fn end(mut self) {
        self.lease.stop();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let report = self
                    .reports
                    .recv()
                    .await
                    .expect("call closed before Drained");
                if matches!(report.kind, MediaReportKind::Drained) {
                    return;
                }
            }
        })
        .await
        .expect("negotiated call drained");
        drop(self.peer);
    }
}

/// A local tone player feeding into `LocalPlayback` (optionally with a 50 fps video stream).
pub(crate) struct TonePlayer {
    pipeline: gst::Pipeline,
}

impl TonePlayer {
    pub(crate) fn new(local: &LocalPlayback, hz: f64, with_video: bool) -> Self {
        let desc = if with_video {
            format!(
                "audiotestsrc wave=sine freq={hz} volume=0.25 ! audio/x-raw,rate=48000,channels=2 \
                 ! volume name=vol \
                 videotestsrc ! video/x-raw,framerate=50/1,width=64,height=64 \
                 ! fakesink sync=true"
            )
        } else {
            format!(
                "audiotestsrc wave=sine freq={hz} volume=0.25 ! audio/x-raw,rate=48000,channels=2 \
                 ! volume name=vol"
            )
        };
        let pipeline = gst::parse::launch(&desc)
            .unwrap()
            .downcast::<gst::Pipeline>()
            .unwrap();
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));
        let (route, sink) = local.call_sink().expect("call_sink available");
        assert!(route.through_call());
        pipeline.add(&sink).unwrap();
        pipeline.by_name("vol").unwrap().link(&sink).unwrap();
        Self { pipeline }
    }

    pub(crate) fn set(&self, state: gst::State) {
        self.pipeline.set_state(state).unwrap();
        let _ = self.pipeline.state(gst::ClockTime::from_seconds(5));
    }
}

impl Drop for TonePlayer {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}
