//! Which encoder sends the camera in the room's codec, and the raw format it takes. It is
//! chosen once per call, when the codec is known, so the camera is captured straight into that
//! format: one conversion from the device, none before the encoder. Hardware H.264 comes first
//! (VA, then the other platforms'), `openh264enc` after; VP8 is `vp8enc`. A hardware encoder
//! the compatibility policy excludes (`encoder_compatibility.rs`) is skipped before it is tried.
//! The send line that runs it is `camera_send.rs`'s.
//!
//! Each encoder's rate is the send-rate owner's (`send_rate.rs`), set live through the encoder's
//! own property in its own unit (measured following a live change on this host: `vah264enc`,
//! `vp8enc`, `openh264enc`; the mapping follows webrtcsink, gst-plugins-rs 0.15.4). Encoders whose
//! unit isn't known here keep their own rate and are adapted by size only.

use crate::{
    diagnostics, encoder_compatibility,
    negotiation::Codec,
    pipeline::{MediaResult, android_codecs, element, ready_codec},
};
use gst::prelude::*;
use gstreamer as gst;

const KEYFRAME_INTERVAL_FRAMES: u32 = 30;

/// How an encoder takes its target rate.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rate {
    /// `bitrate`, kilobits per second (`u32`).
    Kilobits,
    /// `bitrate`, bits per second (`u32`).
    Bits,
    /// `target-bitrate`, bits per second (`i32`).
    TargetBits,
    /// Not known here: the encoder keeps its own.
    Unknown,
}

impl Rate {
    fn of(factory: &str) -> Self {
        match factory {
            "vah264enc" => Self::Kilobits,
            "openh264enc" => Self::Bits,
            "vp8enc" => Self::TargetBits,
            _ => Self::Unknown,
        }
    }
}

/// Raw formats an encoder may take from system memory, the cheapest for the camera first.
const RAW_FORMATS: [&str; 2] = ["NV12", "I420"];

/// The call's camera encoder: its factory and the raw format the capture produces for it.
#[derive(Clone)]
pub(crate) struct VideoEncoder {
    factory: String,
    raw_format: &'static str,
}

impl VideoEncoder {
    /// The first usable encoder for `codec` on this host.
    pub fn choose(codec: Codec) -> MediaResult<Self> {
        let encoder = match codec {
            Codec::Vp8 => element("vp8enc")?,
            Codec::H264 => h264_hardware().map_or_else(|| element("openh264enc"), Ok)?,
        };
        let raw_format = raw_input(&encoder).ok_or(papo_sdk::MediaFatalError::UnsupportedCodec)?;
        diagnostics::codec_selected(&encoder, "encoder");
        diagnostics::camera_format(raw_format);
        let factory = encoder
            .factory()
            .map(|factory| factory.name().to_string())
            .ok_or(papo_sdk::MediaFatalError::Internal)?;
        Ok(Self {
            factory,
            raw_format,
        })
    }

    /// The raw format the capture hands the encoder.
    pub fn raw_format(&self) -> &'static str {
        self.raw_format
    }

    /// A new encoder element, configured for a call and starting at `bitrate_bps`.
    pub fn build(&self, bitrate_bps: u32) -> MediaResult<gst::Element> {
        let encoder = element(&self.factory)?;
        match self.factory.as_str() {
            "vp8enc" => {
                encoder.set_property("deadline", 1i64);
                encoder.set_property_from_str("end-usage", "cbr");
                // libwebrtc's real-time rate buffer (1 s, starting at 0.5): the default 6 s let
                // it put out twice its target for seconds after a change (measured), which the
                // estimator reads as congestion. Keyframes at most 3× a frame's share.
                encoder.set_property("buffer-size", 1000i32);
                encoder.set_property("buffer-initial-size", 500i32);
                encoder.set_property("buffer-optimal-size", 600i32);
                encoder.set_property("overshoot", 15i32);
                encoder.set_property("max-intra-bitrate", 300i32);
                encoder.set_property(
                    "keyframe-max-dist",
                    i32::try_from(KEYFRAME_INTERVAL_FRAMES).unwrap_or(i32::MAX),
                );
            }
            "openh264enc" => {
                // Its default rate control ("quality") ignores the bitrate.
                encoder.set_property_from_str("rate-control", "bitrate");
                encoder.set_property("gop-size", KEYFRAME_INTERVAL_FRAMES);
            }
            "vah264enc" => {
                encoder.set_property_from_str("rate-control", "cbr");
                encoder.set_property("key-int-max", KEYFRAME_INTERVAL_FRAMES);
            }
            _ => {}
        }
        self.set_bitrate(&encoder, bitrate_bps);
        Ok(encoder)
    }

    /// Asks `encoder`, built by this, for `bitrate_bps` from now on. Whether it complies is
    /// measured at its output, not assumed.
    pub fn set_bitrate(&self, encoder: &gst::Element, bitrate_bps: u32) {
        match Rate::of(&self.factory) {
            Rate::Kilobits => encoder.set_property("bitrate", bitrate_bps / 1000),
            Rate::Bits => encoder.set_property("bitrate", bitrate_bps),
            Rate::TargetBits => {
                encoder.set_property(
                    "target-bitrate",
                    i32::try_from(bitrate_bps).unwrap_or(i32::MAX),
                );
            }
            Rate::Unknown => {}
        }
    }
}

/// The first hardware H.264 encoder that starts here and writes Main profile.
fn h264_hardware() -> Option<gst::Element> {
    let main = gst::Caps::builder("video/x-h264")
        .field("profile", "main")
        .build();
    let names = ["vah264enc", "vtenc_h264_hw", "mfh264enc", "d3d11h264enc"];
    names
        .into_iter()
        .map(str::to_owned)
        .chain(android_codecs("amcvidenc-"))
        .filter(|name| encoder_compatibility::allows(name))
        .find_map(|name| ready_codec(&name, "src", &main))
}

/// The cheapest of [`RAW_FORMATS`] that `encoder` takes from system memory.
fn raw_input(encoder: &gst::Element) -> Option<&'static str> {
    let accepted = encoder.static_pad("sink")?.pad_template_caps();
    RAW_FORMATS.into_iter().find(|format| {
        let raw = gst::Caps::builder("video/x-raw")
            .field("format", *format)
            .build();
        accepted.can_intersect(&raw)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_encoders_take_i420_and_va_takes_nv12() {
        crate::init_gstreamer().unwrap();
        assert_eq!(
            VideoEncoder::choose(Codec::Vp8).unwrap().raw_format(),
            "I420"
        );
        let h264 = VideoEncoder::choose(Codec::H264).unwrap();
        let expected = match h264.factory.as_str() {
            "vah264enc" => "NV12",
            "openh264enc" => "I420",
            // Another platform's encoder: whatever it takes, it is one of the two.
            _ => h264.raw_format,
        };
        assert_eq!(h264.raw_format(), expected);
    }
}
