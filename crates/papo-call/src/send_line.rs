//! A video publication's send line (the camera's, or a shared screen's): an `appsrc` taking the
//! source's frames, a scaler to the size being sent (and, for a screen, a cap on its frame rate),
//! the call's encoder, the payloader and the transceiver it feeds. It is made once per publication
//! and outlives each feed, so the source can close (off, a new facing, a failure) or be suspended
//! for bandwidth without renegotiating it: with nothing attached it sends nothing. Its transceiver
//! is `inactive` until [`SendLine::introduce`] (the offer that first publishes it,
//! `publication.rs`), then `sendonly` for the call. Its packets go nowhere until that offer is
//! answered ([`SendLine::answered`]), even once an offer made for another reason carries it: the
//! server classes a stream by its first packet, by the offer and intents it holds then, so one
//! that arrived before the introducing offer would never be announced. Size, rate and frame rate
//! change live (`retarget`); the scaler passes frames through untouched while they are already
//! the size sent. The `appsrc` restamps what it takes and drops the oldest frame when the encoder falls behind,
//! so publication never queues more than two frames. A source that gives the encoder nothing is
//! caught by a watch on its output, which fails the publication the way any of its elements'
//! errors do, without holding up the engine.

use crate::{
    negotiation::{Codec, sender},
    pipeline::{Branch, MediaResult, PadProbe, RequestedPad, element, filter, pad, queue},
    send_rate::Size,
    transport_cc,
    video_encoder::{VideoContent, VideoEncoder},
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
use gstreamer_video as video;
use gstreamer_webrtc as rtc;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

/// How long a source that started publishing has to reach the encoder's output.
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(5);
/// Maximum automatic in-line encoder recoveries per publication line within one call.
const MAX_ENCODER_RECOVERIES: u8 = 1;

/// How a new line sends until the send-rate owner retargets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineStart {
    /// The size frames are scaled to; `None` sends them at the source's own size (a screen's,
    /// fitted by its capture).
    pub size: Option<Size>,
    pub bitrate_bps: u32,
    /// The encoder's settings follow what is sent.
    pub content: VideoContent,
    /// Frames per second at most (a screen's); `None` sends every frame the source gives.
    pub max_frames_per_second: Option<u32>,
}

/// The persistent RTP packetizing tail attached to a [`SendLine`]'s fixed `webrtcbin` pad.
/// Kept intact across encoder replacement so SSRC, RTP sequence numbers, timestamps, and
/// picture IDs remain continuous on the negotiated stream.
struct RtpTail {
    sink: gst::Pad,
    branch: Branch,
}

/// The replaceable upstream encoding chain feeding a [`SendLine`]'s [`RtpTail`].
struct LineChain {
    input: app::AppSrc,
    /// The size frames are scaled to before the encoder, and the size it asks for; `None` for a
    /// line sent at its source's size.
    size: Option<(gst::Element, Size)>,
    /// The frame rate cap, for a line that has one: the element, the line's own most, and the
    /// most asked now.
    limit: Option<FrameLimit>,
    format: &'static str,
    encoder: gst::Element,
    rate: VideoEncoder,
    /// The encoder's output: frames pass it whether or not negotiation lets them leave.
    encoded: gst::Pad,
    /// Bytes the encoder put out so far.
    encoded_bytes: Arc<AtomicU64>,
    branch: Branch,
}

pub(crate) struct SendLine {
    codec: Codec,
    content: VideoContent,
    ssrc: Option<u32>,
    /// The capture's raw pixel format; if an encoder fallback expects a different format, the
    /// rebuilt chain inserts a `videoconvert` so the capture stays open.
    capture_format: &'static str,
    /// Current target size (for lines that scale).
    current_size: Option<Size>,
    /// Line's maximum frame rate cap and current requested rate (for lines that cap rate).
    max_frames_per_second: Option<u32>,
    current_fps: Option<u32>,
    /// The bitrate last asked of the encoder, in bits per second.
    asked_bps: u32,
    /// The watch for the first frame of the capture last attached, until it sees one.
    watch: Option<tokio::task::AbortHandle>,
    /// Automatic in-line encoder recoveries performed on this line.
    recoveries: u8,
    /// The chain (or tail) failed and was torn down; the next explicit publish rebuilds it on `target`.
    broken: bool,
    transceiver: rtc::WebRTCRTPTransceiver,
    /// An offer has published the line (its transceiver is `sendonly`).
    introduced: AtomicBool,
    /// The introducing offer was answered: its packets go out.
    open: Arc<AtomicBool>,
    // On teardown (`Drop`), `target` is released before `tail` and `chain` stop so an
    // unnegotiated peer pad that parked a push is flushed before elements transition to `Null`.
    chain: Option<LineChain>,
    tail: Option<RtpTail>,
    target: Option<RequestedPad>,
}

impl SendLine {
    /// A new line for `codec` on `peer`, taking `raw` frames (or frames that bring their own
    /// caps) and sending them as `start` says
    /// (until [`Self::retarget`]); its transceiver is `inactive` until [`Self::introduce`].
    pub fn new(
        graph: &gst::Pipeline,
        peer: &gst::Element,
        codec: Codec,
        encoder: &VideoEncoder,
        raw: Option<&gst::Caps>,
        start: LineStart,
        avoid_ssrcs: &[u32],
    ) -> MediaResult<Self> {
        let caps = codec.caps();
        let mut offered = caps.clone();
        transport_cc::offer(offered.make_mut());
        let (target, transceiver) = sender(peer, &offered)?;
        // Not sent until an offer publishes it (`publication.rs`).
        transceiver.set_direction(rtc::WebRTCRTPTransceiverDirection::Inactive);
        let ssrc = choose_non_colliding_ssrc(avoid_ssrcs);
        let open = Arc::new(AtomicBool::new(false));
        let capture_format = encoder.raw_format();
        let mut line = Self {
            codec,
            content: start.content,
            ssrc,
            capture_format,
            current_size: start.size,
            max_frames_per_second: start.max_frames_per_second,
            current_fps: start.max_frames_per_second,
            asked_bps: start.bitrate_bps,
            watch: None,
            recoveries: 0,
            broken: false,
            transceiver,
            introduced: AtomicBool::new(false),
            open,
            chain: None,
            tail: None,
            target: Some(target),
        };
        let target_pad = line
            .target
            .as_ref()
            .ok_or(papo_sdk::MediaFatalError::Internal)?
            .pad
            .clone();
        let tail = build_rtp_tail(graph, &target_pad, codec, ssrc, &line.open)?;
        let tail_sink = tail.sink.clone();
        line.tail = Some(tail);
        let chain = build_encoder_chain(
            graph,
            &tail_sink,
            ChainSpec {
                encoder,
                capture_format,
                raw,
                size: start.size,
                max_fps: start.max_frames_per_second,
                asked_fps: start.max_frames_per_second,
                bitrate_bps: start.bitrate_bps,
                content: start.content,
            },
        )?;
        line.chain = Some(chain);
        Ok(line)
    }

    /// Whether an offer has published the line.
    pub fn introduced(&self) -> bool {
        self.introduced.load(Ordering::Acquire)
    }

    /// Sends the line from the offer about to be made on, for the rest of the call. Its packets
    /// wait for that offer's answer ([`Self::answered`]).
    pub fn introduce(&self) {
        self.transceiver
            .set_direction(rtc::WebRTCRTPTransceiverDirection::Sendonly);
        self.introduced.store(true, Ordering::Release);
    }

    /// An answer arrived. Lines are introduced only while no offer awaits its answer, so for an
    /// introduced line still held this is its introducing offer's: its packets go out from here,
    /// starting with a keyframe (what was encoded before went nowhere).
    pub fn answered(&self) {
        if self.introduced() && !self.open.swap(true, Ordering::AcqRel) {
            self.keyframe();
        }
    }

    /// Where captured frames go in, once [`Self::take`] has said what they are.
    pub fn input(&self) -> Option<&app::AppSrc> {
        self.chain.as_ref().map(|chain| &chain.input)
    }

    /// The frames that go in from now on are `raw` (another capture's, of its own size).
    pub fn take(&self, raw: &gst::Caps) {
        if let Some(chain) = &self.chain {
            chain.input.set_caps(Some(raw));
        }
    }

    /// Sends at `size` (on a line that scales), at most `frames_per_second` (on a line that caps
    /// its rate, never above the line's own most) and at `bitrate_bps` from now on; `None` keeps
    /// what the line sends. A new size reaches the encoder with the next frame, and its stream
    /// starts anew at it; a new rate drops frames from the next one.
    pub fn retarget(
        &mut self,
        size: Option<Size>,
        frames_per_second: Option<u32>,
        bitrate_bps: u32,
    ) {
        if let Some(size) = size
            && self.current_size.is_some()
        {
            self.current_size = Some(size);
        }
        if let (Some(most), Some(asked)) = (self.max_frames_per_second, frames_per_second) {
            self.current_fps = Some(asked.min(most));
        }
        let Some(chain) = &mut self.chain else {
            self.asked_bps = bitrate_bps;
            return;
        };
        if let (Some((scaled, sent)), Some(size)) = (&mut chain.size, size)
            && *sent != size
        {
            scaled.set_property("caps", sized(chain.format, size));
            *sent = size;
        }
        if let (Some(limit), Some(asked)) = (&mut chain.limit, frames_per_second) {
            let asked = asked.min(limit.most);
            if limit.asked != asked {
                limit.element.set_property("max-rate", frames(asked));
                limit.asked = asked;
            }
        }
        // Asked again only when it changed: the estimate moves up to ten times a second.
        if self.asked_bps != bitrate_bps {
            chain.rate.set_bitrate(&chain.encoder, bitrate_bps);
            self.asked_bps = bitrate_bps;
        }
    }

    /// Asks the encoder for a keyframe, so receivers decode again at once after a pause.
    pub fn keyframe(&self) {
        if let Some(chain) = &self.chain {
            let event = video::UpstreamForceKeyUnitEvent::builder()
                .all_headers(true)
                .build();
            chain.encoded.send_event(event);
        }
    }

    /// Bytes the encoder has put out since the chain was made.
    pub fn encoded_bytes(&self) -> u64 {
        self.chain
            .as_ref()
            .map_or(0, |chain| chain.encoded_bytes.load(Ordering::Relaxed))
    }

    /// Whether `source` is this line's encoder element (or one of its children).
    pub fn owns_encoder(&self, source: &gst::Object) -> bool {
        self.chain.as_ref().is_some_and(|chain| {
            source == chain.encoder.upcast_ref::<gst::Object>()
                || source.has_as_ancestor(&chain.encoder)
        })
    }

    /// Whether `source` belongs to this line's persistent RTP packetizer tail.
    pub fn owns_tail(&self, source: &gst::Object) -> bool {
        self.tail
            .as_ref()
            .is_some_and(|tail| tail.branch.owns(source))
    }

    /// Whether the line still has automatic encoder recovery budget remaining.
    pub fn can_recover_encoder(&self) -> bool {
        self.recoveries < MAX_ENCODER_RECOVERIES && self.tail.is_some()
    }

    /// Replaces only the upstream encoding chain in front of the persistent RTP payloader tail
    /// using `new_encoder`, preserving the payloader's RTP sequence numbers, timestamps, SSRC,
    /// codec, transceiver, and publication state.
    pub fn recover_encoder(
        &mut self,
        graph: &gst::Pipeline,
        new_encoder: &VideoEncoder,
        raw: Option<&gst::Caps>,
    ) -> MediaResult<()> {
        self.stop_expecting();
        let tail_sink = self
            .tail
            .as_ref()
            .ok_or(papo_sdk::MediaFatalError::Internal)?
            .sink
            .clone();
        self.chain = None;
        let chain = build_encoder_chain(
            graph,
            &tail_sink,
            ChainSpec {
                encoder: new_encoder,
                capture_format: self.capture_format,
                raw,
                size: self.current_size,
                max_fps: self.max_frames_per_second,
                asked_fps: self.current_fps,
                bitrate_bps: self.asked_bps,
                content: self.content,
            },
        )?;
        self.recoveries = self.recoveries.saturating_add(1);
        self.broken = false;
        self.chain = Some(chain);
        if self.open.load(Ordering::Acquire) {
            self.keyframe();
        }
        Ok(())
    }

    /// Tears down a failed encoding chain (and the RTP tail only if `tail_failed`) while keeping
    /// the negotiated `webrtcbin` pad intact so a later user re-enable can rebuild on the same
    /// m-line.
    pub fn mark_broken(&mut self, tail_failed: bool) {
        self.stop_expecting();
        self.chain = None;
        if tail_failed {
            self.tail = None;
        }
        self.broken = true;
    }

    /// Rebuilds a previously broken chain (and tail if it had failed) before attaching a new feed.
    pub fn rebuild_if_broken(
        &mut self,
        graph: &gst::Pipeline,
        encoder: &VideoEncoder,
        raw: Option<&gst::Caps>,
    ) -> MediaResult<()> {
        if !self.broken && self.chain.is_some() && self.tail.is_some() {
            return Ok(());
        }
        if self.tail.is_none() {
            let target_pad = self
                .target
                .as_ref()
                .ok_or(papo_sdk::MediaFatalError::Internal)?
                .pad
                .clone();
            self.tail = Some(build_rtp_tail(
                graph,
                &target_pad,
                self.codec,
                self.ssrc,
                &self.open,
            )?);
        }
        let tail_sink = self
            .tail
            .as_ref()
            .ok_or(papo_sdk::MediaFatalError::Internal)?
            .sink
            .clone();
        self.capture_format = encoder.raw_format();
        let chain = build_encoder_chain(
            graph,
            &tail_sink,
            ChainSpec {
                encoder,
                capture_format: self.capture_format,
                raw,
                size: self.current_size,
                max_fps: self.max_frames_per_second,
                asked_fps: self.current_fps,
                bitrate_bps: self.asked_bps,
                content: self.content,
            },
        )?;
        self.broken = false;
        self.chain = Some(chain);
        Ok(())
    }

    /// Watches for the encoder's first frame from a capture just attached, calling `flowing` when
    /// it comes or `timed_out` after [`FIRST_FRAME_WAIT`]. Both callbacks are fenced by the
    /// caller's watch serial so a late timeout never fails a subsequent capture.
    pub fn expect_frames(
        &mut self,
        flowing: impl FnOnce() + Send + 'static,
        timed_out: impl FnOnce() + Send + 'static,
    ) {
        self.stop_expecting();
        let Some(encoded) = self.chain.as_ref().map(|chain| chain.encoded.clone()) else {
            return;
        };
        let watch = tokio::spawn(async move {
            if PadProbe::flowing(&encoded, FIRST_FRAME_WAIT).await.is_ok() {
                flowing();
            } else {
                timed_out();
            }
        });
        self.watch = Some(watch.abort_handle());
    }

    /// The capture was detached: its first frame is no longer awaited.
    pub fn stop_expecting(&mut self) {
        if let Some(watch) = self.watch.take() {
            watch.abort();
        }
    }

    pub fn owns(&self, source: &gst::Object) -> bool {
        self.chain
            .as_ref()
            .is_some_and(|chain| chain.branch.owns(source))
            || self
                .tail
                .as_ref()
                .is_some_and(|tail| tail.branch.owns(source))
    }
}

struct ChainSpec<'a> {
    encoder: &'a VideoEncoder,
    capture_format: &'static str,
    raw: Option<&'a gst::Caps>,
    size: Option<Size>,
    max_fps: Option<u32>,
    asked_fps: Option<u32>,
    bitrate_bps: u32,
    content: VideoContent,
}

fn build_rtp_tail(
    graph: &gst::Pipeline,
    target: &gst::Pad,
    codec: Codec,
    ssrc: Option<u32>,
    open: &Arc<AtomicBool>,
) -> MediaResult<RtpTail> {
    let caps = codec.caps();
    let elements = match codec {
        Codec::Vp8 => {
            let pay = element("rtpvp8pay")?;
            pay.set_property("pt", 96u32);
            if let Some(ssrc) = ssrc {
                pay.set_property("ssrc", ssrc);
            }
            pay.set_property_from_str("picture-id-mode", "15-bit");
            transport_cc::stamp(&pay)?;
            vec![pay]
        }
        Codec::H264 => {
            let pay = element("rtph264pay")?;
            let advertised = element("capssetter")?;
            advertised.set_property("caps", &caps);
            pay.set_property("pt", 96u32);
            if let Some(ssrc) = ssrc {
                pay.set_property("ssrc", ssrc);
            }
            pay.set_property("config-interval", -1i32);
            pay.set_property_from_str("aggregate-mode", "zero-latency");
            transport_cc::stamp(&pay)?;
            vec![
                element("h264parse")?,
                filter(
                    &gst::Caps::builder("video/x-h264")
                        .field("profile", "main")
                        .build(),
                )?,
                pay,
                advertised,
            ]
        }
    };
    let sink = pad(&elements[0], "sink")?;
    if let Some(sent) = elements.last() {
        hold_until(&pad(sent, "src")?, open);
        #[cfg(feature = "benchmark-telemetry")]
        crate::telemetry::watch_sent_rtp(&pad(sent, "src")?);
    }
    let branch = Branch::attach_to_pad(graph, elements, None, target)?;
    Ok(RtpTail { sink, branch })
}

fn build_encoder_chain(
    graph: &gst::Pipeline,
    tail_sink: &gst::Pad,
    spec: ChainSpec<'_>,
) -> MediaResult<LineChain> {
    let input = app::AppSrc::builder()
        .format(gst::Format::Time)
        .is_live(true)
        .do_timestamp(true)
        .max_buffers(2)
        .leaky_type(app::AppLeakyType::Downstream)
        .build();
    if let Some(raw) = spec.raw {
        input.set_caps(Some(raw));
    }
    let format = spec.encoder.raw_format();
    let rate = spec.encoder.clone();
    let encoder = spec.encoder.build(spec.content, spec.bitrate_bps)?;
    let encoded = pad(&encoder, "src")?;
    let encoded_bytes = Arc::new(AtomicU64::new(0));
    count(&encoded, &encoded_bytes);
    let mut elements = vec![input.clone().upcast(), queue(2, 0)?];
    if spec.capture_format != format {
        elements.push(element("videoconvert")?);
    }
    let limit = match spec.max_fps {
        Some(most) => {
            let asked = spec.asked_fps.unwrap_or(most).min(most);
            let element = element("videorate")?;
            element.set_property("drop-only", true);
            element.set_property("max-rate", frames(asked));
            elements.push(element.clone());
            Some(FrameLimit {
                element,
                most,
                asked,
            })
        }
        None => None,
    };
    let size = match spec.size {
        Some(size) => {
            let scaled = filter(&sized(format, size))?;
            elements.extend([element("videoscale")?, scaled.clone()]);
            Some((scaled, size))
        }
        None => None,
    };
    elements.push(encoder.clone());
    let branch = Branch::attach_to_pad(graph, elements, None, tail_sink)?;
    Ok(LineChain {
        input,
        size,
        limit,
        format,
        encoder,
        rate,
        encoded,
        encoded_bytes,
        branch,
    })
}

impl Drop for SendLine {
    fn drop(&mut self) {
        self.stop_expecting();
        if let Some(target) = self.target.take() {
            if let Some(peer) = target.pad.peer() {
                let _ = peer.unlink(&target.pad);
            }
            drop(target);
        }
        self.tail = None;
        self.chain = None;
    }
}

/// A line's cap on its frame rate.
struct FrameLimit {
    /// The `videorate` that drops frames past the cap.
    element: gst::Element,
    /// The line's own most, in frames a second: never asked above.
    most: u32,
    /// The most asked now, in frames a second.
    asked: u32,
}

/// A frame rate as `videorate`'s `max-rate` takes it.
fn frames(frames_per_second: u32) -> i32 {
    i32::try_from(frames_per_second).unwrap_or(i32::MAX)
}

/// Drops what leaves through `sent` until `open`, then lets everything through for good.
fn hold_until(sent: &gst::Pad, open: &Arc<AtomicBool>) {
    let open = Arc::clone(open);
    sent.add_probe(
        gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
        move |_, _| {
            if open.load(Ordering::Acquire) {
                gst::PadProbeReturn::Remove
            } else {
                gst::PadProbeReturn::Drop
            }
        },
    );
}

/// Adds what passes `encoded` to `bytes`.
fn count(encoded: &gst::Pad, bytes: &Arc<AtomicU64>) {
    let bytes = Arc::clone(bytes);
    encoded.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        if let Some(buffer) = info.buffer() {
            bytes.fetch_add(buffer.size() as u64, Ordering::Relaxed);
        }
        gst::PadProbeReturn::Ok
    });
}

/// `format` frames of `size`, any rate.
fn sized(format: &str, size: Size) -> gst::Caps {
    gst::Caps::builder("video/x-raw")
        .field("format", format)
        .field("width", i32::try_from(size.width_px).unwrap_or(i32::MAX))
        .field("height", i32::try_from(size.height_px).unwrap_or(i32::MAX))
        .build()
}

/// Best-effort selection of a non-zero local RTP SSRC outside `avoid` (recently signalled CSRC
/// assignment IDs on this PeerConnection), using OS entropy (`getrandom`). Returns `None` if OS
/// entropy is unavailable, letting GStreamer choose its default SSRC.
fn choose_non_colliding_ssrc(avoid: &[u32]) -> Option<u32> {
    choose_non_colliding_ssrc_with(avoid, || getrandom::u32().ok())
}

fn choose_non_colliding_ssrc_with(
    avoid: &[u32],
    mut next: impl FnMut() -> Option<u32>,
) -> Option<u32> {
    loop {
        let candidate = next()?;
        if candidate != 0 && !avoid.contains(&candidate) {
            return Some(candidate);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_zero_and_forbidden_candidates_before_selecting_allowed() {
        let avoid = [0x1111_2222, 0x3333_4444];
        let mut draws = [0, 0x1111_2222, 0x3333_4444, 0x5555_6666]
            .into_iter()
            .map(Some);
        let chosen = choose_non_colliding_ssrc_with(&avoid, || draws.next().flatten());
        assert_eq!(chosen, Some(0x5555_6666));
    }

    #[test]
    fn os_entropy_ssrc_is_nonzero_and_avoids_signalled_csrcs() {
        let mut avoid = Vec::new();
        for _ in 0..32 {
            let ssrc = choose_non_colliding_ssrc(&avoid).expect("OS entropy available");
            assert_ne!(ssrc, 0);
            assert!(!avoid.contains(&ssrc));
            avoid.push(ssrc);
        }
    }
}
