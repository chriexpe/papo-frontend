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
    pipeline::{Branch, MediaResult, PadProbe, element, filter, pad, queue},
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

pub(crate) struct SendLine {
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
    /// The bitrate last asked of the encoder, in bits per second.
    asked_bps: u32,
    /// The encoder's output: frames pass it whether or not negotiation lets them leave.
    encoded: gst::Pad,
    /// Bytes the encoder put out so far.
    encoded_bytes: Arc<AtomicU64>,
    /// The watch for the first frame of the capture last attached, until it sees one.
    watch: Option<tokio::task::AbortHandle>,
    transceiver: rtc::WebRTCRTPTransceiver,
    /// An offer has published the line (its transceiver is `sendonly`).
    introduced: AtomicBool,
    /// The introducing offer was answered: its packets go out.
    open: Arc<AtomicBool>,
    branch: Branch,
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
        let LineStart {
            size,
            bitrate_bps,
            content,
            max_frames_per_second,
        } = start;
        let input = app::AppSrc::builder()
            .format(gst::Format::Time)
            .is_live(true)
            .do_timestamp(true)
            .max_buffers(2)
            .leaky_type(app::AppLeakyType::Downstream)
            .build();
        if let Some(raw) = raw {
            input.set_caps(Some(raw));
        }
        let caps = codec.caps();
        let mut offered = caps.clone();
        transport_cc::offer(offered.make_mut());
        let (target, transceiver) = sender(peer, &offered)?;
        // Not sent until an offer publishes it (`publication.rs`).
        transceiver.set_direction(rtc::WebRTCRTPTransceiverDirection::Inactive);
        let format = encoder.raw_format();
        let rate = encoder.clone();
        let encoder = encoder.build(content, bitrate_bps)?;
        let encoded = pad(&encoder, "src")?;
        let encoded_bytes = Arc::new(AtomicU64::new(0));
        count(&encoded, &encoded_bytes);
        let mut elements = vec![input.clone().upcast(), queue(2, 0)?];
        let limit = match max_frames_per_second {
            Some(most) => {
                // Drops frames past the cap and never repeats one: a still screen sends none.
                let element = element("videorate")?;
                element.set_property("drop-only", true);
                element.set_property("max-rate", frames(most));
                elements.push(element.clone());
                Some(FrameLimit {
                    element,
                    most,
                    asked: most,
                })
            }
            None => None,
        };
        let scaled = match size {
            Some(size) => {
                let scaled = filter(&sized(format, size))?;
                elements.extend([element("videoscale")?, scaled.clone()]);
                Some((scaled, size))
            }
            None => None,
        };
        elements.push(encoder.clone());
        let ssrc = choose_non_colliding_ssrc(avoid_ssrcs);
        match codec {
            Codec::Vp8 => {
                let pay = element("rtpvp8pay")?;
                pay.set_property("pt", 96u32);
                if let Some(ssrc) = ssrc {
                    pay.set_property("ssrc", ssrc);
                }
                pay.set_property_from_str("picture-id-mode", "15-bit");
                transport_cc::stamp(&pay)?;
                elements.push(pay);
            }
            Codec::H264 => {
                let pay = element("rtph264pay")?;
                let advertised = element("capssetter")?;
                // The room advertises Main level 5.0 with level asymmetry. Encoders may
                // write a lower level and different constraint flags in their SPS.
                advertised.set_property("caps", &caps);
                pay.set_property("pt", 96u32);
                if let Some(ssrc) = ssrc {
                    pay.set_property("ssrc", ssrc);
                }
                pay.set_property("config-interval", -1i32);
                pay.set_property_from_str("aggregate-mode", "zero-latency");
                transport_cc::stamp(&pay)?;
                elements.extend([
                    element("h264parse")?,
                    filter(
                        &gst::Caps::builder("video/x-h264")
                            .field("profile", "main")
                            .build(),
                    )?,
                    pay,
                    advertised,
                ]);
            }
        }
        let open = Arc::new(AtomicBool::new(false));
        if let Some(sent) = elements.last() {
            hold_until(&pad(sent, "src")?, &open);
            #[cfg(feature = "benchmark-telemetry")]
            crate::telemetry::watch_sent_rtp(&pad(sent, "src")?);
        }
        // Negotiated codec preferences supply the send line's format before the first frame.
        let branch = Branch::attach(graph, elements, None, Some(target))?;
        Ok(Self {
            input,
            size: scaled,
            limit,
            format,
            encoder,
            rate,
            asked_bps: bitrate_bps,
            encoded,
            encoded_bytes,
            watch: None,
            transceiver,
            introduced: AtomicBool::new(false),
            open,
            branch,
        })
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
    pub fn input(&self) -> &app::AppSrc {
        &self.input
    }

    /// The frames that go in from now on are `raw` (another capture's, of its own size).
    pub fn take(&self, raw: &gst::Caps) {
        self.input.set_caps(Some(raw));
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
        if let (Some((scaled, sent)), Some(size)) = (&mut self.size, size)
            && *sent != size
        {
            scaled.set_property("caps", sized(self.format, size));
            *sent = size;
        }
        if let (Some(limit), Some(asked)) = (&mut self.limit, frames_per_second) {
            let asked = asked.min(limit.most);
            if limit.asked != asked {
                limit.element.set_property("max-rate", frames(asked));
                limit.asked = asked;
            }
        }
        // Asked again only when it changed: the estimate moves up to ten times a second.
        if self.asked_bps != bitrate_bps {
            self.rate.set_bitrate(&self.encoder, bitrate_bps);
            self.asked_bps = bitrate_bps;
        }
    }

    /// Asks the encoder for a keyframe, so receivers decode again at once after a pause.
    pub fn keyframe(&self) {
        let event = video::UpstreamForceKeyUnitEvent::builder()
            .all_headers(true)
            .build();
        self.encoded.send_event(event);
    }

    /// Bytes the encoder has put out since the line was made.
    pub fn encoded_bytes(&self) -> u64 {
        self.encoded_bytes.load(Ordering::Relaxed)
    }

    /// Watches for the encoder's first frame from a capture just attached, and calls
    /// `flowing` when it comes: the capture and the encoder work, and the line's format is known.
    /// Watched there, not at the transceiver, where a line not yet negotiated holds frames back.
    /// With none after [`FIRST_FRAME_WAIT`], the encoder posts an error on the graph's bus, which
    /// the engine handles as the publication's failure. On the engine's runtime; returns at once.
    pub fn expect_frames(&mut self, flowing: impl FnOnce() + Send + 'static) {
        self.stop_expecting();
        let encoded = self.encoded.clone();
        let watch = tokio::spawn(async move {
            if PadProbe::flowing(&encoded, FIRST_FRAME_WAIT).await.is_ok() {
                flowing();
                return;
            }
            if let Some(encoder) = encoded.parent_element() {
                let error = gst::message::Error::builder(
                    gst::ResourceError::Failed,
                    "the source gave the encoder no frames",
                )
                .src(&encoder)
                .build();
                let _ = encoder.post_message(error);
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
        self.branch.owns(source)
    }
}

impl Drop for SendLine {
    fn drop(&mut self) {
        self.stop_expecting();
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
