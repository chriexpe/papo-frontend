//! The camera's send line: an `appsrc` taking captured frames, the call's encoder, the payloader
//! and the transceiver it feeds. It is negotiated as sending once and outlives each capture, so
//! the camera can close (off, a new facing, a failure) without renegotiating it: with no
//! capture attached it sends nothing. The `appsrc` restamps what it takes and drops the oldest
//! frame when the encoder falls behind, so publication never queues more than two frames. A
//! capture that gives the encoder nothing is caught by a watch on its output, which fails the
//! camera the way any of its elements' errors do, without holding up the engine.

use crate::{
    negotiation::{Codec, sender},
    pipeline::{Branch, MediaResult, PadProbe, element, filter, pad, queue},
    video_encoder::VideoEncoder,
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
use std::time::Duration;

/// How long a camera that started publishing has to reach the encoder's output.
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(5);

pub(crate) struct SendLine {
    input: app::AppSrc,
    /// The encoder's output: frames pass it whether or not negotiation lets them leave.
    encoded: gst::Pad,
    /// The watch for the first frame of the capture last attached, until it sees one.
    watch: Option<tokio::task::AbortHandle>,
    branch: Branch,
}

impl SendLine {
    /// A new line for `codec` on `peer`, taking `raw` frames; it starts sending.
    pub fn new(
        graph: &gst::Pipeline,
        peer: &gst::Element,
        codec: Codec,
        encoder: &VideoEncoder,
        raw: &gst::Caps,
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
        let (target, _) = sender(peer, &caps)?;
        let encoder = encoder.build()?;
        let encoded = pad(&encoder, "src")?;
        let mut elements = vec![input.clone().upcast(), queue(2, 0)?, encoder];
        match codec {
            Codec::Vp8 => {
                let pay = element("rtpvp8pay")?;
                pay.set_property("pt", 96u32);
                pay.set_property_from_str("picture-id-mode", "15-bit");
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
        // Negotiated codec preferences supply the send line's format before the first frame.
        let branch = Branch::attach(graph, elements, None, Some(target))?;
        Ok(Self {
            input,
            encoded,
            watch: None,
            branch,
        })
    }

    /// Where captured frames go in.
    pub fn input(&self) -> &app::AppSrc {
        &self.input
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
