//! Which encoder sends the camera in the room's codec, and the raw format it takes. It is
//! chosen once per call, when the codec is known, so the camera is captured straight into that
//! format: one conversion from the device, none before the encoder. Hardware H.264 comes first
//! (VA, then the other platforms'), `openh264enc` after; VP8 is `vp8enc`. The send line that
//! runs it is `camera_send.rs`'s.
//!
//! Bitrates are fixed for now: `vp8enc` and `openh264enc` get one; the hardware encoders keep
//! their own default until the send-rate owner sets every encoder's rate.

use crate::{
    diagnostics,
    negotiation::Codec,
    pipeline::{MediaResult, android_codecs, element, ready_codec},
};
use gst::prelude::*;
use gstreamer as gst;

const BITRATE_BPS: u32 = 600_000;
const KEYFRAME_INTERVAL_FRAMES: u32 = 30;

/// Raw formats an encoder may take from system memory, the cheapest for the camera first.
const RAW_FORMATS: [&str; 2] = ["NV12", "I420"];

/// The call's camera encoder: its factory and the raw format the capture produces for it.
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

    /// A new encoder element, configured for a call.
    pub fn build(&self) -> MediaResult<gst::Element> {
        let encoder = element(&self.factory)?;
        match self.factory.as_str() {
            "vp8enc" => {
                encoder.set_property("deadline", 1i64);
                encoder.set_property(
                    "target-bitrate",
                    i32::try_from(BITRATE_BPS).unwrap_or(i32::MAX),
                );
                encoder.set_property(
                    "keyframe-max-dist",
                    i32::try_from(KEYFRAME_INTERVAL_FRAMES).unwrap_or(i32::MAX),
                );
            }
            "openh264enc" => {
                encoder.set_property("bitrate", BITRATE_BPS);
                encoder.set_property("gop-size", KEYFRAME_INTERVAL_FRAMES);
            }
            _ => {}
        }
        Ok(encoder)
    }
}

/// The first hardware H.264 encoder that starts here and writes Main profile.
fn h264_hardware() -> Option<gst::Element> {
    let main = gst::Caps::builder("video/x-h264")
        .field("profile", "main")
        .build();
    let names = [
        "vah264enc",
        "vaapih264enc",
        "vtenc_h264_hw",
        "mfh264enc",
        "d3d11h264enc",
    ];
    names
        .into_iter()
        .map(str::to_owned)
        .chain(android_codecs("amcvidenc-"))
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
            "vah264enc" | "vaapih264enc" => "NV12",
            "openh264enc" => "I420",
            // Another platform's encoder: whatever it takes, it is one of the two.
            _ => h264.raw_format,
        };
        assert_eq!(h264.raw_format(), expected);
    }
}
