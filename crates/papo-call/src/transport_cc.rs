//! Transport-wide congestion control feedback (TWCC) on the call's lines: the `transport-cc`
//! header extension each line offers, the stamp each sending payloader writes, and the feedback
//! the call returns for what it receives. Sending lines (the microphone, the camera) carry it so
//! the server's feedback covers the whole uplink, audio included, which the call's estimator
//! (`bandwidth_estimate.rs`) reads. Receiving lines offer it, and the call answers every 100 ms,
//! so the server's own estimator paces what it forwards at a measured rate.
//!
//! The call always makes the offer (the server only answers), so the ID offered here is the one
//! negotiated. The mechanism follows webrtcsink (gst-plugins-rs 0.15.4, `webrtcsink/imp.rs`,
//! `configure_congestion_control`), reimplemented: no code is copied.

use crate::pipeline::MediaResult;
use gstreamer as gst;
use gstreamer_rtp::{self as rtp, prelude::*};
use gstreamer_sdp as sdp;
use papo_sdk::MediaFatalError;

pub(crate) const URI: &str =
    "http://www.ietf.org/id/draft-holmer-rmcat-transport-wide-cc-extensions-01";

/// Free on every line: the microphone's audio level is 9, the route mark 14.
const ID: u32 = 3;

/// How often the call returns feedback for what it receives, in nanoseconds. rtpsession's
/// default (none: one report per marked packet) sent no feedback at all to the server (measured).
const FEEDBACK_INTERVAL_NS: u64 = 100_000_000;

/// Offers the extension, and the feedback that goes with it, on a line with `caps`.
pub(crate) fn offer(caps: &mut gst::CapsRef) {
    if let Some(fields) = caps.structure_mut(0) {
        fields.set(format!("extmap-{ID}"), URI);
        fields.set("rtcp-fb-transport-cc", true);
    }
}

/// Makes `payloader` write the extension on every packet it sends.
pub(crate) fn stamp(payloader: &gst::Element) -> MediaResult<()> {
    let extension =
        rtp::RTPHeaderExtension::create_from_uri(URI).ok_or(MediaFatalError::DeviceError)?;
    extension.set_id(ID);
    payloader.emit_by_name::<()>("add-extension", &[&extension]);
    Ok(())
}

/// Whether the answer kept the extension on `media`, under the ID offered.
pub(crate) fn negotiated(media: &sdp::SDPMediaRef) -> bool {
    media.attributes().any(|attribute| {
        if attribute.key() != "extmap" {
            return false;
        }
        let Some(value) = attribute.value() else {
            return false;
        };
        let mut parts = value.split_ascii_whitespace();
        let id = parts
            .next()
            .and_then(|specifier| specifier.split('/').next())
            .and_then(|id| id.parse::<u32>().ok());
        id == Some(ID) && parts.next() == Some(URI)
    })
}

/// Makes `peer` return feedback for what it receives, every [`FEEDBACK_INTERVAL_NS`]. Once its
/// transport exists (it connected); calling it again changes nothing.
pub(crate) fn feed_back(peer: &gst::Element) {
    let Some(bin) = peer.downcast_ref::<gst::Bin>() else {
        return;
    };
    let rtpbin = bin
        .iterate_elements()
        .into_iter()
        .flatten()
        .find(|element| {
            element
                .factory()
                .is_some_and(|factory| factory.name() == "rtpbin")
        });
    let Some(rtpbin) = rtpbin else {
        return;
    };
    // One session per transport; the call bundles everything on the first.
    for id in 0u32.. {
        let Some(session) =
            rtpbin.emit_by_name::<Option<gst::glib::Object>>("get-internal-session", &[&id])
        else {
            break;
        };
        session.set_property("twcc-feedback-interval", FEEDBACK_INTERVAL_NS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(extmap: &str) -> sdp::SDPMessage {
        sdp::SDPMessage::parse_buffer(
            format!("v=0\r\nm=video 9 RTP/AVP 96\r\na=mid:0\r\n{extmap}").as_bytes(),
        )
        .unwrap()
    }

    #[test]
    fn the_answer_keeps_the_extension_only_under_the_offered_id() {
        gst::init().unwrap();
        let kept = media(&format!("a=extmap:3 {URI}\r\n"));
        assert!(negotiated(kept.media(0).unwrap()));
        let moved = media(&format!("a=extmap:5 {URI}\r\n"));
        assert!(!negotiated(moved.media(0).unwrap()));
        let other = media("a=extmap:3 urn:ietf:params:rtp-hdrext:sdes:mid\r\n");
        assert!(!negotiated(other.media(0).unwrap()));
        assert!(!negotiated(media("").media(0).unwrap()));
    }

    #[test]
    fn a_stamped_payloader_offers_what_it_writes() {
        gst::init().unwrap();
        let payloader = gst::ElementFactory::make("rtpopuspay").build().unwrap();
        stamp(&payloader).unwrap();
        let written: gst::Array = payloader.property("extensions");
        let ids: Vec<u32> = written
            .iter()
            .filter_map(|value| value.get::<rtp::RTPHeaderExtension>().ok())
            .filter(|extension| extension.uri().as_deref() == Some(URI))
            .map(|extension| extension.id())
            .collect();
        assert_eq!(ids, [ID]);
        let mut caps = gst::Caps::new_empty_simple("application/x-rtp");
        offer(caps.make_mut());
        let fields = caps.structure(0).unwrap();
        assert_eq!(fields.get::<&str>(format!("extmap-{ID}").as_str()), Ok(URI));
    }
}
