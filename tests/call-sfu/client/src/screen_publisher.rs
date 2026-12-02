//! A test publisher that shares a screen with sound through the backend's own protocol, for the
//! screen-audio proof: papo-call publishes neither (slice C brings the screen, outgoing screen
//! sound is deferred), so this stands in for a client that does. It is a plain `webrtcbin`
//! peer: one microphone line (a tone), then, while sharing, the screen's picture (VP8 test
//! pattern) and its sound (another tone), each `sendonly`, after `screen_share_start`; the
//! receive lines the backend expects in a first offer (six video, eight microphone and two
//! screen-audio); stopping turns the screen's lines `inactive` after `screen_share_stop`, as a
//! sharing client renegotiates. Not production code, and VP8 rooms only.

use super::{Result, screen_publisher_graph::build};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_sdp as sdp;
use gstreamer_webrtc as rtc;
use papo_api::{
    RestClient,
    gateway::{Command, Event, Gateway, KnownEvent},
};
use papo_sdk::Uuid;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc;

const SDP_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) struct ScreenPublisher {
    gateway: Gateway,
    channel: String,
    user: String,
    peer: String,
    pipeline: gst::Pipeline,
    webrtc: gst::Element,
    /// The screen's picture and sound lines.
    screen: [rtc::WebRTCRTPTransceiver; 2],
    /// Whether this publisher currently intends to share.
    sharing: bool,
    /// Opened once the server has announced `screen_sharing: true`, so `screen` and
    /// `screen_audio` never race the server's concurrent `voice_state_update` broadcasts.
    screen_audio_open: Arc<AtomicBool>,
    candidates: mpsc::UnboundedReceiver<(u32, String)>,
}

/// What a publisher waits for.
pub(super) enum Input {
    Event(Option<Event>),
    /// A local candidate and its line.
    Candidate((u32, String)),
}

impl ScreenPublisher {
    /// Joins `channel` as `rest`'s user (`user`), unmuted, sharing at once: the microphone sends
    /// `mic_hz`, the share's sound `screen_hz`.
    pub(super) async fn join(
        rest: &RestClient,
        user: Uuid,
        channel: &str,
        mic_hz: f64,
        screen_hz: f64,
    ) -> Result<Self> {
        let mut gateway = Gateway::connect(rest).await?;
        gateway
            .send(&Command::VoiceJoin {
                channel_id: channel.into(),
            })
            .await?;
        let peer = loop {
            if let Some(Event::Known(KnownEvent::VoiceJoined(joined))) = gateway.next().await? {
                break joined.peer_id;
            }
        };
        gateway
            .send(&Command::VoiceMute {
                channel_id: channel.into(),
                muted: false,
            })
            .await?;
        gateway
            .send(&Command::ScreenShareStart {
                channel_id: channel.into(),
            })
            .await?;
        let (pipeline, webrtc, screen, screen_audio_open, candidates) = build(mic_hz, screen_hz)?;
        // Each send line declares its SSRC only once its encoder has produced caps; the SFU
        // matches RTP to a line by it, so the first offer waits for them.
        let limit = tokio::time::Instant::now() + SDP_TIMEOUT;
        while webrtc
            .sink_pads()
            .iter()
            .any(|pad| pad.current_caps().is_none())
        {
            if tokio::time::Instant::now() > limit {
                return Err("the publisher's encoders never started".into());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let mut publisher = Self {
            gateway,
            channel: channel.into(),
            user: user.to_string(),
            peer,
            pipeline,
            webrtc,
            screen,
            sharing: true,
            screen_audio_open,
            candidates,
        };
        publisher.offer().await?;
        Ok(publisher)
    }

    /// Waits for the next signalling event or local candidate. Only this waits, so it can be
    /// raced against other participants without losing one half-handled (`handle` does that).
    pub(super) async fn input(&mut self) -> Result<Input> {
        tokio::select! {
            event = self.gateway.next() => Ok(Input::Event(event?)),
            candidate = self.candidates.recv() => {
                Ok(Input::Candidate(candidate.ok_or("candidates closed")?))
            }
        }
    }

    /// Handles `input`: applies a description, answers an offer, or sends a candidate.
    pub(super) async fn handle(&mut self, input: Input) -> Result {
        match input {
            Input::Event(Some(Event::Known(event))) => self.receive(event).await,
            Input::Event(_) => Ok(()),
            Input::Candidate((index, candidate)) => {
                self.gateway
                    .send(&Command::VoiceIceCandidate {
                        channel_id: self.channel.clone(),
                        candidate,
                        sdp_mid: None,
                        sdp_mline_index: Some(i64::from(index)),
                    })
                    .await?;
                Ok(())
            }
        }
    }

    async fn receive(&mut self, event: KnownEvent) -> Result {
        match event {
            KnownEvent::VoiceAnswer(answer) if answer.peer_id == self.peer => {
                self.remote(&answer.sdp, rtc::WebRTCSDPType::Answer).await?;
            }
            KnownEvent::VoiceOffer(offer) if offer.peer_id == self.peer => {
                self.remote(&offer.sdp, rtc::WebRTCSDPType::Offer).await?;
                let sdp = self.local("create-answer").await?;
                self.gateway
                    .send(&Command::VoiceAnswer {
                        channel_id: self.channel.clone(),
                        sdp,
                    })
                    .await?;
            }
            KnownEvent::VoiceICECandidate(candidate) if candidate.peer_id == self.peer => {
                let index = candidate
                    .sdp_mline_index
                    .and_then(|index| u32::try_from(index).ok())
                    .unwrap_or(0);
                self.webrtc
                    .emit_by_name::<()>("add-ice-candidate", &[&index, &candidate.candidate]);
            }
            KnownEvent::VoiceStateUpdate(state) if state.user_id == self.user => {
                // Only open on the fresh screen-video announcement (`screen_audio` still false) so
                // a stale queued update from an earlier share cannot release RTP before it.
                if self.sharing && state.screen_sharing && !state.screen_audio {
                    self.screen_audio_open.store(true, Ordering::Release);
                }
            }
            KnownEvent::Error(error) => {
                return Err(format!("the publisher was refused ({:?})", error.code).into());
            }
            _ => {}
        }
        Ok(())
    }

    /// Stops sharing: the server first, then an offer with the screen's lines inactive.
    pub(super) async fn stop_sharing(&mut self) -> Result {
        self.sharing = false;
        self.screen_audio_open.store(false, Ordering::Release);
        self.gateway
            .send(&Command::ScreenShareStop {
                channel_id: self.channel.clone(),
            })
            .await?;
        self.screen_lines(rtc::WebRTCRTPTransceiverDirection::Inactive);
        self.offer().await
    }

    /// Shares again on the same lines.
    pub(super) async fn share_again(&mut self) -> Result {
        self.sharing = true;
        self.screen_audio_open.store(false, Ordering::Release);
        self.gateway
            .send(&Command::ScreenShareStart {
                channel_id: self.channel.clone(),
            })
            .await?;
        self.screen_lines(rtc::WebRTCRTPTransceiverDirection::Sendonly);
        self.offer().await
    }

    pub(super) async fn leave(mut self) -> Result {
        self.gateway
            .send(&Command::VoiceLeave {
                channel_id: self.channel.clone(),
            })
            .await?;
        self.pipeline.set_state(gst::State::Null)?;
        self.gateway.close().await?;
        Ok(())
    }

    fn screen_lines(&self, direction: rtc::WebRTCRTPTransceiverDirection) {
        for line in &self.screen {
            line.set_property("direction", direction);
        }
    }

    async fn offer(&mut self) -> Result {
        let sdp = self.local("create-offer").await?;
        self.gateway
            .send(&Command::VoiceOffer {
                channel_id: self.channel.clone(),
                sdp,
            })
            .await?;
        Ok(())
    }

    async fn local(&self, action: &str) -> Result<String> {
        let field = if action == "create-offer" {
            "offer"
        } else {
            "answer"
        };
        let reply = promise(|promise| {
            self.webrtc
                .emit_by_name::<()>(action, &[&None::<gst::Structure>, promise]);
        })
        .await?
        .ok_or("no local description")?;
        let description = reply.get::<rtc::WebRTCSessionDescription>(field)?;
        promise(|promise| {
            self.webrtc
                .emit_by_name::<()>("set-local-description", &[&description, promise]);
        })
        .await?;
        Ok(description.sdp().as_text()?)
    }

    async fn remote(&self, text: &str, kind: rtc::WebRTCSDPType) -> Result {
        let message = sdp::SDPMessage::parse_buffer(text.as_bytes())?;
        let description = rtc::WebRTCSessionDescription::new(kind, message);
        promise(|promise| {
            self.webrtc
                .emit_by_name::<()>("set-remote-description", &[&description, promise]);
        })
        .await?;
        Ok(())
    }
}

impl Drop for ScreenPublisher {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

async fn promise(emit: impl FnOnce(&gst::Promise)) -> Result<Option<gst::Structure>> {
    let (promise, reply) = gst::Promise::new_future();
    emit(&promise);
    let reply = tokio::time::timeout(SDP_TIMEOUT, reply)
        .await?
        .map_err(|_| "promise dropped")?;
    if reply.as_ref().is_some_and(|reply| reply.has_field("error")) {
        return Err("webrtcbin refused the description".into());
    }
    Ok(reply.map(|reply| reply.to_owned()))
}
