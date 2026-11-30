//! How long a received audio track's jitter buffer waits for a late or missing packet before
//! playing on without it. webrtcbin gives every jitter buffer one budget, its `latency`, which
//! the call sizes for video; a voice track gets its own, shorter one, since the whole call's
//! sound plays that much later. Under max-bundle every track shares one RTP session, so the
//! buffer is found from the track's own pad, upstream through webrtcbin and rtpbin. Which tracks
//! are audio is `negotiation.rs`'s.

use gst::prelude::*;
use gstreamer as gst;

/// A received voice track's jitter budget.
pub(crate) const AUDIO_JITTER_MS: u32 = 50;

/// Pads a received pad passes back to its jitter buffer: webrtcbin's and rtpbin's, then the FEC
/// decoder and payload demuxer (measured on webrtcbin 1.28), with room for a decoder bin.
const MOST_STEPS_TO_JITTER_BUFFER: usize = 12;

/// Gives the jitter buffer behind `track` (a pad webrtcbin added for received audio) the voice
/// budget. `false` if no jitter buffer was found, which leaves webrtcbin's.
pub(crate) fn set_for_audio(track: &gst::Pad) -> bool {
    let Some(buffer) = jitter_buffer_of(track) else {
        return false;
    };
    // Posts the graph a latency message, which recalculates it.
    buffer.set_property("latency", AUDIO_JITTER_MS);
    true
}

/// The `rtpjitterbuffer` feeding `pad`, through ghost pads and single-input elements.
fn jitter_buffer_of(pad: &gst::Pad) -> Option<gst::Element> {
    let mut pad = pad.clone();
    for _ in 0..MOST_STEPS_TO_JITTER_BUFFER {
        if let Some(ghost) = pad.downcast_ref::<gst::GhostPad>() {
            pad = ghost.target()?;
            continue;
        }
        // A bin's input seen from inside it: on through the bin's own pad.
        if let Some(inside) = pad.downcast_ref::<gst::ProxyPad>() {
            pad = inside.internal()?.peer()?;
            continue;
        }
        let element = pad.parent_element()?;
        if element
            .factory()
            .is_some_and(|factory| factory.name() == "rtpjitterbuffer")
        {
            return Some(element);
        }
        let [input] = element.sink_pads().try_into().ok()?;
        pad = input.peer()?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buffer_is_found_through_ghost_pads_and_single_input_elements() {
        gst::init().unwrap();
        let buffer = gst::ElementFactory::make("rtpjitterbuffer")
            .build()
            .unwrap();
        let demux = gst::ElementFactory::make("identity").build().unwrap();
        let session = gst::Bin::new();
        session.add_many([&buffer, &demux]).unwrap();
        buffer.link(&demux).unwrap();
        let out = demux.static_pad("src").unwrap();
        let ghost = gst::GhostPad::with_target(&out).unwrap();
        session.add_pad(&ghost).unwrap();

        assert!(set_for_audio(ghost.upcast_ref()));
        assert_eq!(buffer.property::<u32>("latency"), AUDIO_JITTER_MS);
    }

    #[test]
    fn without_a_jitter_buffer_nothing_changes() {
        gst::init().unwrap();
        let source = gst::ElementFactory::make("audiotestsrc").build().unwrap();
        assert!(!set_for_audio(&source.static_pad("src").unwrap()));
    }
}
