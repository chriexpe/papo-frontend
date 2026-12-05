//! The latency an Opus decoder declares. With in-band FEC, `opusdec` holds back one packet, so
//! a lost packet can be rebuilt from the next. Since 2015 it declares 120 ms instead, the longest
//! an Opus packet may last, from when it starts (Bugzilla 744338; `gst_opus_dec_start`, the same
//! in 1.24 to 1.28 and on main), whatever the packets really are: 20 ms from every Papo client.
//! The whole call then plays 100 ms later than it needs to (measured: 230 → 130 ms in a live RTP
//! chain, with the same FEC recoveries under 5 % loss). Each packet's duration is read from its
//! table of contents (RFC 6716 §3.1), and the decoder declares the longest seen so far, through
//! its public `set_latency`. Which decoder exists, and where, is `receive_audio.rs`'s.
//!
//! Remove once opusdec declares what it holds itself (gstreamer#1743, open). Until then this only
//! acts while the decoder declares its own 120 ms or the value set here: anything else is the
//! decoder's own choice (DRED's longer budget, gstreamer!13061) and is left alone.
//!
//! The longest packet is kept, never lowered: a lower latency mid-call would play the sound
//! earlier and skip some. A sender moving to longer packets is followed one packet late: until
//! the graph's latency is recalculated (about 150 ms, measured), its sound runs that much behind;
//! the queues had the slack, with nothing late measured, which is not a guarantee.

use gstreamer as gst;
use gstreamer_audio::{self as gst_audio, prelude::*};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// The longest an Opus packet may last: what `opusdec` declares with FEC until told otherwise.
const OPUS_PACKET_MAX_NS: u64 = 120_000_000;

/// Keeps `decoder`'s declared latency at the longest packet it has been given, while `decoder`
/// is GStreamer's `opusdec` with `use-inband-fec` enabled and still declares its own 120 ms
/// constant `(120 ms, 120 ms)` or the value last set here. A new stream (`StreamStart`) or a
/// decoder restart resets the tracked high-water mark so an earlier stream's longer packets do
/// not inflate a fresh stream.
pub(crate) fn follow_packets(decoder: &gst::Element) {
    if !decoder
        .factory()
        .is_some_and(|factory| factory.name() == "opusdec")
    {
        return;
    }
    if !decoder.has_property("use-inband-fec") || !decoder.property::<bool>("use-inband-fec") {
        return;
    }
    let Some(audio_decoder) = decoder.clone().downcast::<gst_audio::AudioDecoder>().ok() else {
        return;
    };
    let Some(input) = decoder.static_pad("sink") else {
        return;
    };
    let longest_ns = Arc::new(AtomicU64::new(0));
    // What this module last declared; 0 before it declared anything.
    let set_ns = Arc::new(AtomicU64::new(0));
    let reset_longest = Arc::clone(&longest_ns);
    let reset_set = Arc::clone(&set_ns);
    input.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, move |_, info| {
        if let Some(event) = info.event()
            && matches!(event.view(), gst::EventView::StreamStart(_))
        {
            reset_longest.store(0, Ordering::Relaxed);
            reset_set.store(0, Ordering::Relaxed);
        }
        gst::PadProbeReturn::Ok
    });
    let kinds = gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST;
    input.add_probe(kinds, move |_, info| {
        let packets: Vec<&gst::BufferRef> = match &info.data {
            Some(gst::PadProbeData::Buffer(packet)) => vec![packet.as_ref()],
            Some(gst::PadProbeData::BufferList(list)) => list.iter().collect(),
            _ => return gst::PadProbeReturn::Ok,
        };
        let Some(duration_ns) = packets
            .iter()
            .filter_map(|packet| audio_duration_ns(packet))
            .max()
        else {
            return gst::PadProbeReturn::Ok;
        };
        let longest = longest_ns
            .fetch_max(duration_ns, Ordering::Relaxed)
            .max(duration_ns);
        let (min, max) = audio_decoder.latency();
        let declared_min = min.nseconds();
        let declared_max = max.map(gst::ClockTime::nseconds);
        if let Some(held) = to_declare(
            declared_min,
            declared_max,
            set_ns.load(Ordering::Relaxed),
            longest,
        ) {
            set_ns.store(held, Ordering::Relaxed);
            let held = gst::ClockTime::from_nseconds(held);
            // Posts the graph a latency message, which the engine recalculates on its worker.
            audio_decoder.set_latency(held, held);
        }
        gst::PadProbeReturn::Ok
    });
}

/// What to declare when the decoder declares `(declared_min_ns, declared_max_ns)`, this module
/// last set `set_ns` (0 for never), and the longest packet in the current stream lasted
/// `longest_ns`. Min and max alike: the decoder holds exactly one packet, never less, and waits
/// no longer than that for it. `None` when there is nothing to change, or when the declared pair
/// is neither `opusdec`'s `(120 ms, 120 ms)` FEC constant nor the last pair set here: then it is
/// the decoder's own choice (DRED's longer budget, or an upstream fix).
fn to_declare(
    declared_min_ns: u64,
    declared_max_ns: Option<u64>,
    set_ns: u64,
    longest_ns: u64,
) -> Option<u64> {
    let matches_constant =
        declared_min_ns == OPUS_PACKET_MAX_NS && declared_max_ns == Some(OPUS_PACKET_MAX_NS);
    let matches_ours = set_ns != 0 && declared_min_ns == set_ns && declared_max_ns == Some(set_ns);
    ((matches_constant || matches_ours) && declared_min_ns != longest_ns).then_some(longest_ns)
}

/// The duration of an audio packet, or `None` for a stream header (in-band in Ogg, never over
/// RTP) or a packet without one.
fn audio_duration_ns(packet: &gst::BufferRef) -> Option<u64> {
    if packet.flags().contains(gst::BufferFlags::HEADER) {
        return None;
    }
    let data = packet.map_readable().ok()?;
    if data.starts_with(b"Opus") {
        return None;
    }
    packet_duration_ns(&data)
}

/// How long an Opus packet lasts, from its table of contents: the frames' length times their
/// count. `None` for an empty or malformed packet, which the decoder deals with.
fn packet_duration_ns(packet: &[u8]) -> Option<u64> {
    let toc = *packet.first()?;
    let config = toc >> 3;
    // Tenths of a millisecond: SILK 10/20/40/60, hybrid 10/20, CELT 2.5/5/10/20 (RFC 6716 §3.1).
    let frame_tenths_ms: u64 = match config {
        0..=11 => [100, 200, 400, 600][usize::from(config % 4)],
        12..=15 => [100, 200][usize::from(config % 2)],
        _ => [25, 50, 100, 200][usize::from(config % 4)],
    };
    let frames = match toc & 0b11 {
        0 => 1,
        1 | 2 => 2,
        _ => u64::from(*packet.get(1)? & 0b0011_1111),
    };
    let duration_ns = frame_tenths_ms * frames * 100_000;
    (frames > 0 && duration_ns <= OPUS_PACKET_MAX_NS).then_some(duration_ns)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    #[test]
    fn a_packet_lasts_its_frames_length_times_their_count() {
        // Code 0 (one frame) for these two. CELT fullband 20 ms: what opusenc sends by default.
        assert_eq!(packet_duration_ns(&[31 << 3, 0xff]), Some(20 * MS));
        // SILK 60 ms.
        assert_eq!(packet_duration_ns(&[3 << 3]), Some(60 * MS));
        // Hybrid 20 ms, two frames of equal size.
        assert_eq!(packet_duration_ns(&[(13 << 3) | 1]), Some(40 * MS));
        // CELT 2.5 ms, code 3 with 6 frames.
        assert_eq!(packet_duration_ns(&[(16 << 3) | 3, 6]), Some(15 * MS));
        // SILK 20 ms, code 3 with 6 frames: the 120 ms most.
        assert_eq!(packet_duration_ns(&[(1 << 3) | 3, 6]), Some(120 * MS));
    }

    #[test]
    fn only_opusdecs_constant_or_a_shorter_value_is_replaced() {
        // opusdec's own (120 ms, 120 ms), at the start and after a restart.
        assert_eq!(
            to_declare(120 * MS, Some(120 * MS), 0, 20 * MS),
            Some(20 * MS)
        );
        assert_eq!(
            to_declare(120 * MS, Some(120 * MS), 20 * MS, 20 * MS),
            Some(20 * MS)
        );
        // Ours, raised by a longer packet; then unchanged: no setter call, no recalculation.
        assert_eq!(
            to_declare(20 * MS, Some(20 * MS), 20 * MS, 60 * MS),
            Some(60 * MS)
        );
        assert_eq!(to_declare(60 * MS, Some(60 * MS), 60 * MS, 60 * MS), None);
        // Anything else is the decoder's own: DRED's longer budget (!13061), an asymmetric
        // (min, max) range, or an upstream fix declaring the packet duration itself.
        assert_eq!(to_declare(200 * MS, Some(200 * MS), 0, 20 * MS), None);
        assert_eq!(to_declare(120 * MS, Some(240 * MS), 0, 20 * MS), None);
        assert_eq!(to_declare(120 * MS, None, 0, 20 * MS), None);
        assert_eq!(to_declare(20 * MS, Some(20 * MS), 0, 20 * MS), None);
        assert_eq!(to_declare(20 * MS, Some(20 * MS), 60 * MS, 60 * MS), None);
    }

    #[test]
    fn headers_have_no_duration() {
        gst::init().unwrap();
        let header = gst::Buffer::from_slice(*b"OpusHead\x01\x02");
        assert_eq!(audio_duration_ns(&header), None);
        let mut flagged = gst::Buffer::from_slice([31u8 << 3]);
        flagged
            .get_mut()
            .unwrap()
            .set_flags(gst::BufferFlags::HEADER);
        assert_eq!(audio_duration_ns(&flagged), None);
        assert_eq!(
            audio_duration_ns(&gst::Buffer::from_slice([31u8 << 3])),
            Some(20 * MS)
        );
    }

    #[test]
    fn a_malformed_packet_has_no_duration() {
        assert_eq!(packet_duration_ns(&[]), None);
        // Code 3 without its frame count byte.
        assert_eq!(packet_duration_ns(&[(31 << 3) | 3]), None);
        // Code 3 with no frames.
        assert_eq!(packet_duration_ns(&[(31 << 3) | 3, 0]), None);
        // More than 120 ms: 40 ms frames, 4 of them.
        assert_eq!(packet_duration_ns(&[(2 << 3) | 3, 4]), None);
    }

    /// Encodes `frame_ms` packets into `decoder` until the end of a short stream, and returns
    /// the latency it declared then, in ms (stopping clears it).
    fn decode(decoder: &gst::Element, frame_ms: i32) -> u64 {
        let source = gst::ElementFactory::make("audiotestsrc")
            .property("num-buffers", 20)
            .build()
            .unwrap();
        let encoder = gst::ElementFactory::make("opusenc")
            .property_from_str("frame-size", &frame_ms.to_string())
            .build()
            .unwrap();
        let sink = gst::ElementFactory::make("fakesink").build().unwrap();
        let graph = gst::Pipeline::new();
        graph.add_many([&source, &encoder, decoder, &sink]).unwrap();
        gst::Element::link_many([&source, &encoder, decoder, &sink]).unwrap();
        graph.set_state(gst::State::Playing).unwrap();
        let bus = graph.bus().unwrap();
        let end = bus.timed_pop_filtered(
            gst::ClockTime::from_seconds(5),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        );
        assert_eq!(end.map(|m| m.type_()), Some(gst::MessageType::Eos));
        let audio_decoder = decoder
            .clone()
            .downcast::<gst_audio::AudioDecoder>()
            .unwrap();
        let declared_ms = audio_decoder.latency().0.mseconds();
        graph.set_state(gst::State::Null).unwrap();
        graph
            .remove_many([&source, &encoder, decoder, &sink])
            .unwrap();
        declared_ms
    }

    #[test]
    fn the_decoder_grows_within_a_stream_and_resets_across_restarts() {
        gst::init().unwrap();
        let decoder = gst::ElementFactory::make("opusdec")
            .property("use-inband-fec", true)
            .build()
            .unwrap();
        follow_packets(&decoder);
        assert_eq!(decode(&decoder, 40), 40);
        // A new stream after restart resets the high-water mark so 20 ms packets declare 20 ms.
        assert_eq!(decode(&decoder, 20), 20);
        // Raising again on a later stream still follows the longer packets.
        assert_eq!(decode(&decoder, 60), 60);
    }

    #[test]
    fn mid_stream_increases_raise_latency_and_decreases_never_lower_it() {
        gst::init().unwrap();
        let decoder = gst::ElementFactory::make("opusdec")
            .property("use-inband-fec", true)
            .build()
            .unwrap();
        follow_packets(&decoder);
        let src = gstreamer_app::AppSrc::builder()
            .format(gst::Format::Time)
            .caps(
                &gst::Caps::builder("audio/x-opus")
                    .field("rate", 48_000i32)
                    .field("channels", 2i32)
                    .field("channel-mapping-family", 0i32)
                    .build(),
            )
            .build();
        let sink = gstreamer_app::AppSink::builder().sync(false).build();
        let graph = gst::Pipeline::new();
        graph
            .add_many([src.upcast_ref(), &decoder, sink.upcast_ref()])
            .unwrap();
        gst::Element::link_many([src.upcast_ref(), &decoder, sink.upcast_ref()]).unwrap();
        graph.set_state(gst::State::Playing).unwrap();
        let _ = graph.state(gst::ClockTime::from_seconds(5));
        let audio_decoder = decoder
            .clone()
            .downcast::<gst_audio::AudioDecoder>()
            .unwrap();
        let encode_packet = |frame_ms: i32| -> Vec<u8> {
            let tone = gst::ElementFactory::make("audiotestsrc")
                .property("num-buffers", 10i32)
                .build()
                .unwrap();
            let enc = gst::ElementFactory::make("opusenc")
                .property_from_str("frame-size", &frame_ms.to_string())
                .build()
                .unwrap();
            let out = gstreamer_app::AppSink::builder().sync(false).build();
            let pipe = gst::Pipeline::new();
            pipe.add_many([&tone, &enc, out.upcast_ref()]).unwrap();
            gst::Element::link_many([&tone, &enc, out.upcast_ref()]).unwrap();
            pipe.set_state(gst::State::Playing).unwrap();
            let sample = out.pull_sample().unwrap();
            let bytes = sample.buffer().unwrap().map_readable().unwrap().to_vec();
            pipe.set_state(gst::State::Null).unwrap();
            bytes
        };
        let p20 = encode_packet(20);
        let p60 = encode_packet(60);
        let mut pts_ms = 0u64;
        let mut push_and_wait = |bytes: &[u8], dur_ms: u64| {
            let mut buf = gst::Buffer::from_slice(bytes.to_vec());
            if let Some(b) = buf.get_mut() {
                b.set_pts(gst::ClockTime::from_mseconds(pts_ms));
                b.set_duration(gst::ClockTime::from_mseconds(dur_ms));
            }
            pts_ms += dur_ms;
            src.push_buffer(buf).unwrap();
        };
        // FEC primes on packet 1 and outputs on packet 2.
        push_and_wait(&p20, 20);
        push_and_wait(&p20, 20);
        let _ = sink.pull_sample().unwrap();
        assert_eq!(audio_decoder.latency().0.mseconds(), 20);
        // Increase to 60 ms packet -> raises to 60 ms.
        push_and_wait(&p60, 60);
        let _ = sink.pull_sample().unwrap();
        assert_eq!(audio_decoder.latency().0.mseconds(), 60);
        // Decrease back to 20 ms within same stream -> never lowers mid-stream.
        push_and_wait(&p20, 20);
        let _ = sink.pull_sample().unwrap();
        assert_eq!(audio_decoder.latency().0.mseconds(), 60);
        graph.set_state(gst::State::Null).unwrap();
    }

    #[test]
    fn fec_disabled_decoder_is_left_alone() {
        gst::init().unwrap();
        let decoder = gst::ElementFactory::make("opusdec")
            .property("use-inband-fec", false)
            .build()
            .unwrap();
        follow_packets(&decoder);
        assert_eq!(decode(&decoder, 20), 0);
    }
}
