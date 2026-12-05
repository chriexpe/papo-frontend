//! Admits incoming SFU video RTP packets by their RFC 3550 CSRC assignment fence before decoding.

use gstreamer as gst;
use gstreamer_rtp::RTPBuffer;
use papo_sdk::{VideoRouteFence, VideoTarget};

pub(crate) fn gate_decoder_input(pad: &gst::Pad, target: VideoTarget, fence: VideoRouteFence) {
    use gst::prelude::*;

    #[cfg(not(feature = "benchmark-telemetry"))]
    let _ = target;

    // This probe belongs to the branch's sink pad and survives for exactly that pad's life.
    // It is downstream of internal jitter/FEC/RTX buffering, before our queue. A buffer that
    // waited upstream during a route change must match the *new branch's* CSRC when it arrives.
    let _ = pad.add_probe(
        gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
        move |_, info| {
            let accepts = |buffer: &gst::BufferRef| accepts_assignment(buffer, fence);
            let accepted = info.buffer().is_some_and(|buffer| accepts(buffer))
                || info
                    .buffer_list()
                    .is_some_and(|list| list.iter().all(accepts));
            #[cfg(feature = "benchmark-telemetry")]
            {
                if accepted {
                    if let Some(buffer) = info.buffer() {
                        record_accepted_packet(buffer, target, fence);
                    } else if let Some(list) = info.buffer_list() {
                        for buffer in list.iter() {
                            record_accepted_packet(buffer, target, fence);
                        }
                    }
                } else {
                    crate::telemetry::record_fence_rejected();
                }
            }
            if accepted {
                gst::PadProbeReturn::Ok
            } else {
                gst::PadProbeReturn::Drop
            }
        },
    );
}

#[cfg(feature = "benchmark-telemetry")]
fn record_accepted_packet(buffer: &gst::BufferRef, target: VideoTarget, fence: VideoRouteFence) {
    if let Ok(packet) = RTPBuffer::from_buffer_readable(buffer) {
        crate::telemetry::record_fence_accepted(
            target,
            u64::from(fence.assignment_id),
            packet.timestamp(),
            packet.is_marker(),
            buffer.pts().map(gst::ClockTime::nseconds),
        );
    }
}

fn accepts_assignment(buffer: &gst::BufferRef, fence: VideoRouteFence) -> bool {
    let Ok(packet) = RTPBuffer::from_buffer_readable(buffer) else {
        return false;
    };
    packet.csrc_count() == 1 && packet.csrc(0) == Some(fence.assignment_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gstreamer_rtp::prelude::RTPBufferExt as _;

    fn packet(seq: u16, csrcs: &[u32]) -> gst::Buffer {
        let mut buffer = gst::Buffer::new_rtp_with_sizes(1, 0, csrcs.len() as u8).unwrap();
        let mut rtp = RTPBuffer::from_buffer_writable(buffer.get_mut().unwrap()).unwrap();
        rtp.set_seq(seq);
        for (idx, &csrc) in csrcs.iter().enumerate() {
            rtp.set_csrc(idx as u8, csrc);
        }
        drop(rtp);
        buffer
    }

    #[test]
    fn slot_reuse_drops_replacement_rtp_before_the_route_and_old_rtp_after_it() {
        gst::init().unwrap();
        let old = VideoRouteFence { assignment_id: 1 };
        let replacement = VideoRouteFence { assignment_id: 2 };
        let old_packet = packet(u16::MAX, &[old.assignment_id]);
        let replacement_packet = packet(0, &[replacement.assignment_id]);
        let unmarked = packet(1, &[]);
        let multi_csrc = packet(2, &[replacement.assignment_id, 99]);

        assert!(accepts_assignment(&old_packet, old));
        assert!(!accepts_assignment(&replacement_packet, old));
        assert!(!accepts_assignment(&unmarked, old));
        assert!(!accepts_assignment(&old_packet, replacement));
        assert!(accepts_assignment(&replacement_packet, replacement));
        for packet in [unmarked, multi_csrc] {
            assert!(!accepts_assignment(&packet, replacement));
        }
    }
}
