//! The camera's send line: an `appsrc` taking captured frames, a scaler to the size being sent,
//! the call's encoder, the payloader and the transceiver it feeds. It is negotiated as sending
//! once and outlives each capture, so the camera can close (off, a new facing, a failure) or be
//! suspended for bandwidth without renegotiating it: with no capture attached it sends nothing.
//! Size and rate change live (`retarget`); the scaler passes frames through untouched while they
//! are already the size sent. The `appsrc` restamps what it takes and drops the oldest frame when
//! the encoder falls behind, so publication never queues more than two frames. A capture that
//! gives the encoder nothing is caught by a watch on its output, which fails the camera the way
//! any of its elements' errors do, without holding up the engine.

use crate::{
    negotiation::{Codec, sender},
    pipeline::{Branch, MediaResult, PadProbe, element, filter, pad, queue},
    send_rate::Size,
    transport_cc,
    video_encoder::VideoEncoder,
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
use gstreamer_video as video;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// How long a camera that started publishing has to reach the encoder's output.
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(5);

pub(crate) struct SendLine {
    input: app::AppSrc,
    /// The size frames are scaled to before the encoder.
    size: gst::Element,
    sent: Size,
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
    branch: Branch,
}

impl SendLine {
    /// A new line for `codec` on `peer`, taking `raw` frames, sending them at `size` and
    /// `bitrate_bps` (until [`Self::retarget`]); it starts sending.
    pub fn new(
        graph: &gst::Pipeline,
        peer: &gst::Element,
        codec: Codec,
        encoder: &VideoEncoder,
        raw: &gst::Caps,
        (size, bitrate_bps): (Size, u32),
    ) -> MediaResult<Self> {
        let input = app::AppSrc::builder()
            .caps(raw)
            .format(gst::Format::Time)
            .is_live(true)
            .do_timestamp(true)
            .max_buffers(2)
            .leaky_type(app::AppLeakyType::Downstream)
            .build();
        let caps = codec.caps();
        let mut offered = caps.clone();
        transport_cc::offer(offered.make_mut());
        let (target, _) = sender(peer, &offered)?;
        let format = encoder.raw_format();
        let rate = encoder.clone();
        let encoder = encoder.build(bitrate_bps)?;
        let encoded = pad(&encoder, "src")?;
        let encoded_bytes = Arc::new(AtomicU64::new(0));
        count(&encoded, &encoded_bytes);
        let scaled = filter(&sized(format, size))?;
        let mut elements = vec![
            input.clone().upcast(),
            queue(2, 0)?,
            element("videoscale")?,
            scaled.clone(),
            encoder.clone(),
        ];
        match codec {
            Codec::Vp8 => {
                let pay = element("rtpvp8pay")?;
                pay.set_property("pt", 96u32);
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
        #[cfg(feature = "benchmark-telemetry")]
        if let Some(sent) = elements.last() {
            crate::telemetry::watch_sent_rtp(&pad(sent, "src")?);
        }
        // Negotiated codec preferences supply the send line's format before the first frame.
        let branch = Branch::attach(graph, elements, None, Some(target))?;
        Ok(Self {
            input,
            size: scaled,
            sent: size,
            format,
            encoder,
            rate,
            asked_bps: bitrate_bps,
            encoded,
            encoded_bytes,
            watch: None,
            branch,
        })
    }

    /// Where captured frames go in, once [`Self::take`] has said what they are.
    pub fn input(&self) -> &app::AppSrc {
        &self.input
    }

    /// The frames that go in from now on are `raw` (another capture's, of its own size).
    pub fn take(&self, raw: &gst::Caps) {
        self.input.set_caps(Some(raw));
    }

    /// Sends at `size` and `bitrate_bps` from now on. A new size reaches the encoder with the
    /// next frame, and its stream starts anew at it.
    pub fn retarget(&mut self, size: Size, bitrate_bps: u32) {
        if self.sent != size {
            self.size.set_property("caps", sized(self.format, size));
            self.sent = size;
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
    /// the engine handles as the camera's failure. On the engine's runtime; returns at once.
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
                    "the camera gave the encoder no frames",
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
