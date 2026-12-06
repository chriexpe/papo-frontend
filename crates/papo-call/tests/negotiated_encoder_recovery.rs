//! Real negotiated WebRTC proof of in-line encoder failure recovery: verifies that replacing only
//! the upstream encoder in front of `SendLine`'s persistent RTP payloader preserves SSRC, RTP
//! sequence-number and timestamp continuity, and actual remote VP8 decoding without renegotiation,
//! and that exhausting the recovery budget fails cleanly and recovers on explicit re-enable.

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
use gstreamer_rtp as rtp;
use gstreamer_sdp as sdp;
use gstreamer_webrtc as rtc;
use papo_call::{GstreamerMediaFactory, MediaDevices, ReceiveSlots};
use papo_sdk::{
    CallAttemptId, CameraFacing, InitialMediaSettings, MediaCommand, MediaEngineFactory,
    MediaLease, MediaReportKind, MediaReportSink, MediaTransportState, VideoCodec,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc;

#[derive(Default)]
struct TestHost {
    camera_sources: Arc<Mutex<Vec<gst::Element>>>,
}

impl TestHost {
    fn pipeline(&self) -> gst::Pipeline {
        self.camera_sources
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|el| el.parent().and_then(|p| p.downcast::<gst::Pipeline>().ok()))
            .expect("camera source attached to call pipeline")
    }
}

impl MediaDevices for TestHost {
    fn microphone(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property_from_str("wave", "silence")
            .build()
            .ok()
    }

    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink")
            .property("sync", false)
            .property("async", false)
            .build()
            .ok()
    }

    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        let src = gst::ElementFactory::make("videotestsrc")
            .property("is-live", true)
            .property_from_str("pattern", "ball")
            .build()
            .ok()?;
        self.camera_sources.lock().unwrap().push(src.clone());
        Some(src)
    }
}

#[derive(Clone, Copy, Debug)]
struct RtpPacketMeta {
    ssrc: u32,
    seqnum: u16,
    timestamp: u32,
}

struct RemoteVideoPeer {
    pipeline: gst::Pipeline,
    webrtc: gst::Element,
    ice_rx: mpsc::UnboundedReceiver<(u32, String)>,
    decoded_frames: Arc<AtomicU64>,
    rtp_packets: Arc<Mutex<Vec<RtpPacketMeta>>>,
}

impl RemoteVideoPeer {
    fn new() -> Self {
        let pipeline = gst::Pipeline::new();
        let webrtc = gst::ElementFactory::make("webrtcbin")
            .property_from_str("bundle-policy", "max-bundle")
            .property("latency", 40u32)
            .build()
            .unwrap();
        pipeline.add(&webrtc).unwrap();

        let (ice_tx, ice_rx) = mpsc::unbounded_channel();
        webrtc.connect("on-ice-candidate", false, move |args| {
            let mline = args[1].get::<u32>().unwrap();
            let candidate = args[2].get::<String>().unwrap();
            let _ = ice_tx.send((mline, candidate));
            None
        });

        let decoded_frames = Arc::new(AtomicU64::new(0));
        let rtp_packets = Arc::new(Mutex::new(Vec::new()));
        let pipe_weak = pipeline.downgrade();
        let frames_cb = Arc::clone(&decoded_frames);
        let rtp_cb = Arc::clone(&rtp_packets);
        webrtc.connect_pad_added(move |_, pad| {
            if pad.direction() != gst::PadDirection::Src {
                return;
            }
            let Some(pipeline) = pipe_weak.upgrade() else {
                return;
            };
            let caps = pad.current_caps().or_else(|| Some(pad.query_caps(None)));
            let is_vp8 = caps.as_ref().is_some_and(|c| {
                c.structure(0)
                    .and_then(|s| s.get::<&str>("encoding-name").ok())
                    .is_some_and(|enc| enc.eq_ignore_ascii_case("VP8"))
            });
            if !is_vp8 {
                let sink = gst::ElementFactory::make("fakesink")
                    .property("sync", false)
                    .property("async", false)
                    .build()
                    .unwrap();
                pipeline.add(&sink).unwrap();
                sink.sync_state_with_parent().unwrap();
                let _ = pad.link(&sink.static_pad("sink").unwrap());
                return;
            }
            let rtp_log = Arc::clone(&rtp_cb);
            pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                if let Some(buf) = info.buffer()
                    && let Ok(pkt) = rtp::RTPBuffer::from_buffer_readable(buf)
                {
                    rtp_log.lock().unwrap().push(RtpPacketMeta {
                        ssrc: pkt.ssrc(),
                        seqnum: pkt.seq(),
                        timestamp: pkt.timestamp(),
                    });
                }
                gst::PadProbeReturn::Ok
            });
            let depay = gst::ElementFactory::make("rtpvp8depay").build().unwrap();
            let dec = gst::ElementFactory::make("vp8dec").build().unwrap();
            let counter = Arc::clone(&frames_cb);
            let sink = app::AppSink::builder()
                .sync(false)
                .async_(false)
                .callbacks(
                    app::AppSinkCallbacks::builder()
                        .new_sample(move |sink| {
                            let _ = sink.pull_sample().map_err(|_| gst::FlowError::Flushing)?;
                            counter.fetch_add(1, Ordering::Relaxed);
                            Ok(gst::FlowSuccess::Ok)
                        })
                        .build(),
                )
                .build();
            pipeline
                .add_many([&depay, &dec, sink.upcast_ref()])
                .unwrap();
            gst::Element::link_many([&depay, &dec, sink.upcast_ref()]).unwrap();
            for el in [sink.upcast_ref(), &dec, &depay] {
                el.sync_state_with_parent().unwrap();
            }
            pad.link(&depay.static_pad("sink").unwrap()).unwrap();
        });

        pipeline.set_state(gst::State::Playing).unwrap();
        Self {
            pipeline,
            webrtc,
            ice_rx,
            decoded_frames,
            rtp_packets,
        }
    }

    async fn answer(&self, offer_sdp: &str) -> String {
        let offer = rtc::WebRTCSessionDescription::new(
            rtc::WebRTCSDPType::Offer,
            sdp::SDPMessage::parse_buffer(offer_sdp.as_bytes()).unwrap(),
        );
        run_promise(|promise| {
            self.webrtc
                .emit_by_name::<()>("set-remote-description", &[&offer, promise]);
        })
        .await;
        let reply = run_promise(|promise| {
            self.webrtc
                .emit_by_name::<()>("create-answer", &[&None::<gst::Structure>, promise]);
        })
        .await
        .expect("create-answer reply");
        let answer = reply
            .get::<rtc::WebRTCSessionDescription>("answer")
            .unwrap();
        run_promise(|promise| {
            self.webrtc
                .emit_by_name::<()>("set-local-description", &[&answer, promise]);
        })
        .await;
        answer.sdp().as_text().unwrap()
    }

    fn add_ice(&self, mline: u32, candidate: &str) {
        self.webrtc
            .emit_by_name::<()>("add-ice-candidate", &[&mline, &candidate]);
    }
}

impl Drop for RemoteVideoPeer {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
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

fn find_factory_element(pipeline: &gst::Pipeline, factory: &str) -> gst::Element {
    pipeline
        .iterate_elements()
        .into_iter()
        .flatten()
        .find(|el| el.factory().is_some_and(|f| f.name() == factory))
        .unwrap_or_else(|| panic!("expected {factory} element in pipeline"))
}

async fn wait_for_offer_and_answer(
    lease: &dyn MediaLease,
    reports: &mut mpsc::Receiver<papo_sdk::MediaReport>,
    peer: &mut RemoteVideoPeer,
) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let wait = deadline
            .checked_duration_since(tokio::time::Instant::now())
            .expect("LocalOffer in time");
        tokio::select! {
            _ = tokio::time::sleep(wait) => panic!("timed out waiting for LocalOffer"),
            Some((mline, candidate)) = peer.ice_rx.recv() => {
                let _ = lease.send(MediaCommand::RemoteIceCandidate {
                    candidate,
                    sdp_mid: None,
                    sdp_mline_index: Some(i64::from(mline)),
                });
            }
            Some(report) = reports.recv() => match report.kind {
                MediaReportKind::LocalIceCandidate { candidate, sdp_mline_index, .. } => {
                    peer.add_ice(sdp_mline_index.and_then(|v| u32::try_from(v).ok()).unwrap_or(0), &candidate);
                }
                MediaReportKind::LocalOffer { sdp, .. } => {
                    let answer = peer.answer(&sdp).await;
                    lease.send(MediaCommand::RemoteAnswer { sdp: answer }).unwrap();
                    return;
                }
                _ => {}
            }
        }
    }
}

#[tokio::test]
async fn negotiated_encoder_failure_recovers_in_line_preserving_rtp_continuity_and_remote_decode() {
    papo_call::init_gstreamer().unwrap();
    let host = Arc::new(TestHost::default());
    let factory = GstreamerMediaFactory::new(
        Arc::clone(&host) as Arc<dyn MediaDevices>,
        ReceiveSlots {
            video: 0,
            audio: 0,
            screen_audio: 0,
        },
    );
    let (sink, mut reports) = MediaReportSink::channel(256);
    let lease = factory
        .start(
            CallAttemptId::from_raw(1),
            vec![],
            InitialMediaSettings::default(),
            sink,
        )
        .await
        .unwrap();

    lease
        .send(MediaCommand::StartNegotiation {
            video_codec: VideoCodec::Vp8,
        })
        .unwrap();
    let mut peer = RemoteVideoPeer::new();
    wait_for_offer_and_answer(lease.as_ref(), &mut reports, &mut peer).await;

    // Wait for ICE/DTLS Connected.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let wait = deadline
            .checked_duration_since(tokio::time::Instant::now())
            .expect("Connected in time");
        tokio::select! {
            _ = tokio::time::sleep(wait) => panic!("timed out waiting for Connected"),
            Some((mline, candidate)) = peer.ice_rx.recv() => {
                let _ = lease.send(MediaCommand::RemoteIceCandidate {
                    candidate,
                    sdp_mid: None,
                    sdp_mline_index: Some(i64::from(mline)),
                });
            }
            Some(report) = reports.recv() => match report.kind {
                MediaReportKind::LocalIceCandidate { candidate, sdp_mline_index, .. } => {
                    peer.add_ice(sdp_mline_index.and_then(|v| u32::try_from(v).ok()).unwrap_or(0), &candidate);
                }
                MediaReportKind::TransportState(MediaTransportState::Connected) => break,
                _ => {}
            }
        }
    }

    // Publish camera and answer the introducing offer.
    lease
        .send(MediaCommand::SetCamera {
            on: true,
            request: 1,
        })
        .unwrap();
    wait_for_offer_and_answer(lease.as_ref(), &mut reports, &mut peer).await;

    // Wait until the remote peer decodes at least 12 real VP8 frames.
    let wait_frames = async |target: u64, peer: &mut RemoteVideoPeer| {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while peer.decoded_frames.load(Ordering::Relaxed) < target {
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for {target} remote decoded frames (have {})",
                peer.decoded_frames.load(Ordering::Relaxed)
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    };
    wait_frames(12, &mut peer).await;

    let graph = host.pipeline();
    let encoder_before = find_factory_element(&graph, "vp8enc");
    let payloader_before = find_factory_element(&graph, "rtpvp8pay");
    let packets_before = peer.rtp_packets.lock().unwrap().len();
    assert!(packets_before > 0, "expected RTP packets before failure");

    // Inject a runtime encoder error on the live encoder element.
    let err_msg =
        gst::message::Error::builder(gst::LibraryError::Encode, "injected vp8enc runtime failure")
            .src(&encoder_before)
            .build();
    graph.bus().unwrap().post(err_msg).unwrap();

    // Wait for remote peer to decode 15 fresh frames AFTER the injected failure while verifying
    // no renegotiation offer or CameraFailed report is emitted.
    let target_after_recovery = peer.decoded_frames.load(Ordering::Relaxed) + 15;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while peer.decoded_frames.load(Ordering::Relaxed) < target_after_recovery {
        let wait = deadline
            .checked_duration_since(tokio::time::Instant::now())
            .expect("remote peer resumed decoding after in-line encoder recovery");
        tokio::select! {
            _ = tokio::time::sleep(wait.min(Duration::from_millis(30))) => {}
            Some(report) = reports.recv() => match report.kind {
                MediaReportKind::LocalOffer { .. } => {
                    panic!("in-line encoder recovery must not renegotiate");
                }
                MediaReportKind::CameraFailed { .. } => {
                    panic!("first encoder failure should recover in-line without CameraFailed");
                }
                _ => {}
            }
        }
    }

    let encoder_after = find_factory_element(&graph, "vp8enc");
    let payloader_after = find_factory_element(&graph, "rtpvp8pay");
    assert_ne!(
        encoder_after, encoder_before,
        "encoder element must have been replaced"
    );
    assert_eq!(
        payloader_after, payloader_before,
        "RTP payloader must stay intact across encoder replacement"
    );

    // Check SSRC equality and monotonic RTP seqnum/timestamp continuity across the recovery seam.
    {
        let packets = peer.rtp_packets.lock().unwrap();
        assert!(
            packets.len() > packets_before + 10,
            "expected continuous post-recovery RTP packets"
        );
        let expected_ssrc = packets[0].ssrc;
        for window in packets.windows(2) {
            let (prev, next) = (window[0], window[1]);
            assert_eq!(next.ssrc, expected_ssrc, "SSRC must remain constant");
            let seq_delta = next.seqnum.wrapping_sub(prev.seqnum);
            assert!(
                (1..1000).contains(&seq_delta),
                "RTP seqnum must stay monotonically increasing across recovery: {} -> {}",
                prev.seqnum,
                next.seqnum
            );
            let ts_delta = next.timestamp.wrapping_sub(prev.timestamp);
            assert!(
                ts_delta < 0x8000_0000,
                "RTP timestamp must not jump backwards across recovery: {} -> {}",
                prev.timestamp,
                next.timestamp
            );
        }
    }

    // Second runtime encoder failure exhausts the recovery budget -> fails cleanly and stops.
    let err_msg2 = gst::message::Error::builder(
        gst::LibraryError::Encode,
        "second injected vp8enc runtime failure",
    )
    .src(&encoder_after)
    .build();
    graph.bus().unwrap().post(err_msg2).unwrap();

    let mut saw_failed = false;
    let mut saw_stop_offer = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !(saw_failed && saw_stop_offer) {
        let wait = deadline
            .checked_duration_since(tokio::time::Instant::now())
            .expect("CameraFailed and stop offer after second failure");
        tokio::select! {
            _ = tokio::time::sleep(wait) => panic!("timed out waiting for second-failure cleanup"),
            Some(report) = reports.recv() => match report.kind {
                MediaReportKind::CameraFailed { request: 1, .. } => saw_failed = true,
                MediaReportKind::LocalOffer { sdp, .. } => {
                    let answer = peer.answer(&sdp).await;
                    lease.send(MediaCommand::RemoteAnswer { sdp: answer }).unwrap();
                    saw_stop_offer = true;
                }
                _ => {}
            }
        }
    }

    // Explicit re-enable rebuilds on the same line and remote peer decodes again.
    let frames_before_reenable = peer.decoded_frames.load(Ordering::Relaxed);
    lease
        .send(MediaCommand::SetCamera {
            on: true,
            request: 2,
        })
        .unwrap();
    wait_for_offer_and_answer(lease.as_ref(), &mut reports, &mut peer).await;
    wait_frames(frames_before_reenable + 12, &mut peer).await;

    let payloader_reenabled = find_factory_element(&graph, "rtpvp8pay");
    assert_eq!(
        payloader_reenabled, payloader_before,
        "explicit re-enable after encoder failure keeps the same RTP payloader"
    );

    lease.stop();
}
