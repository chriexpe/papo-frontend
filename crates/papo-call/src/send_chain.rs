//! The microphone line's end, from the input volume to RTP: a `level` measuring what the
//! microphone gives, the transmission gate's valve (`transmission_gate.rs`), a `level` measuring
//! what is sent, Opus, and the payloader with the RFC 6464 audio level and transport-wide
//! sequence numbers. Where it sits in the line, and the line's other parts, is `mic.rs`'s.
//!
//! The first `level`'s meta is taken off before the second measures, so each packet's audio
//! level is the level of what it carries. Behind a closed valve it is set to silence outright:
//! GStreamer 1.24's `level` (Ubuntu 24.04) did not measure the valve's silence as silence. A
//! closed valve hands Opus silence marked as a gap; Opus still encodes every 20 ms, so packets,
//! sequence numbers and timestamps go on without a break (tested below).

use crate::{
    pipeline::{MediaResult, element, pad},
    send_level::level_writer,
    transmission_gate::TransmissionGate,
    transport_cc,
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_audio::AudioLevelMeta;
use gstreamer_rtp as rtp;
use papo_sdk::MediaFatalError;
use rtp::prelude::*;

/// The RFC 6464 audio level extension's id on the microphone's line, as offered.
pub(crate) const AUDIO_LEVEL_EXTENSION_ID: u8 = 9;

/// The chain's elements, in order, and where the microphone's own level can be read.
pub(crate) struct SendChain {
    pub elements: Vec<gst::Element>,
    /// The first `level`'s output: the level of what the microphone gives, before the valve.
    pub measured: gst::Pad,
}

impl SendChain {
    /// A chain whose valve `gate` sets.
    pub fn new(gate: &TransmissionGate) -> MediaResult<Self> {
        let measuring = level_writer()?;
        let measured = pad(&measuring, "src")?;
        let valve = element("volume")?;
        gate.attach(&valve, &measured);
        let sent = level_writer()?;
        forget_level(&pad(&sent, "sink")?);
        silent_while_closed(&pad(&sent, "src")?, &valve);
        let encoder = element("opusenc")?;
        encoder.set_property("bitrate", 48_000i32);
        encoder.set_property("inband-fec", true);
        encoder.set_property("packet-loss-percentage", 10i32);
        encoder.set_property_from_str("audio-type", "voice");
        let pay = element("rtpopuspay")?;
        pay.set_property("pt", 111u32);
        let extension =
            rtp::RTPHeaderExtension::create_from_uri("urn:ietf:params:rtp-hdrext:ssrc-audio-level")
                .ok_or(MediaFatalError::DeviceError)?;
        extension.set_id(u32::from(AUDIO_LEVEL_EXTENSION_ID));
        pay.emit_by_name::<()>("add-extension", &[&extension]);
        transport_cc::stamp(&pay)?;
        Ok(Self {
            elements: vec![measuring, valve, sent, encoder, pay],
            measured,
        })
    }
}

/// Takes the level meta off every buffer reaching `pad`, so the `level` it feeds writes its own.
fn forget_level(pad: &gst::Pad) {
    pad.add_probe(gst::PadProbeType::BUFFER, |_, info| {
        if let Some(buffer) = info.buffer_mut()
            && buffer.meta::<AudioLevelMeta>().is_some()
        {
            let buffer = buffer.make_mut();
            while let Some(meta) = buffer.meta_mut::<AudioLevelMeta>() {
                if meta.remove().is_err() {
                    break;
                }
            }
        }
        gst::PadProbeReturn::Ok
    });
}

/// Marks every buffer leaving `pad` while `valve` is closed (muted, or the buffer a gap) as
/// silence, the level of what it carries.
fn silent_while_closed(pad: &gst::Pad, valve: &gst::Element) {
    let valve = valve.downgrade();
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        let muted = valve
            .upgrade()
            .is_some_and(|valve| valve.property::<bool>("mute"));
        if let Some(buffer) = info.buffer_mut()
            && (muted || buffer.flags().contains(gst::BufferFlags::GAP))
        {
            let buffer = buffer.make_mut();
            while let Some(meta) = buffer.meta_mut::<AudioLevelMeta>() {
                if meta.remove().is_err() {
                    break;
                }
            }
            AudioLevelMeta::add(buffer, 127, false);
        }
        gst::PadProbeReturn::Ok
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mic::pcm_caps;
    use gstreamer_app as app;
    use papo_sdk::MicGate;
    use std::sync::{Arc, Mutex};

    const CLOSED: MicGate = MicGate {
        open: false,
        sends: papo_sdk::Sends::Everything,
    };

    /// One RTP packet as sent: sequence number, timestamp, audio level (dB below the overload
    /// point) and payload size.
    #[derive(Clone, Copy, Debug)]
    struct Sent {
        seq: u16,
        timestamp: u32,
        level: u8,
        payload_bytes: usize,
    }

    /// Runs a loud tone through the production chain for 60 buffers of 10 ms, the gate as
    /// `gate_at` says for each buffer index, and returns the packets and, per buffer, the
    /// levels the chain measured before and after the valve and how many level metas it carried.
    fn run(
        gate_at: impl Fn(u64) -> MicGate + Send + Sync + 'static,
    ) -> (Vec<Sent>, Vec<(u8, u8, usize)>) {
        gst::init().unwrap();
        let gate = TransmissionGate::new(gate_at(0));
        let chain = SendChain::new(&gate).unwrap();
        let graph = gst::Pipeline::new();
        let tone = gst::ElementFactory::make("audiotestsrc")
            .property("volume", 0.5f64)
            .property("samplesperbuffer", 480i32)
            .property("num-buffers", 60i32)
            .build()
            .unwrap();
        let caps = gst::ElementFactory::make("capsfilter")
            .property("caps", pcm_caps())
            .build()
            .unwrap();
        let sink = app::AppSink::builder().sync(false).build();
        let mut elements = vec![tone.clone(), caps];
        elements.extend(chain.elements.iter().cloned());
        elements.push(sink.clone().upcast());
        graph.add_many(&elements).unwrap();
        gst::Element::link_many(&elements).unwrap();

        // Each buffer's gate, set just before it is measured (as a press would be).
        let index = Arc::new(Mutex::new(0u64));
        let counter = Arc::clone(&index);
        let setter = gate.clone();
        pad(&tone, "src")
            .unwrap()
            .add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                let mut at = counter.lock().unwrap();
                setter.set(gate_at(*at));
                *at += 1;
                gst::PadProbeReturn::Ok
            });
        let levels = Arc::new(Mutex::new(Vec::new()));
        let before = Arc::new(Mutex::new(0u8));
        let measured_level = Arc::clone(&before);
        chain
            .measured
            .add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                let level = info
                    .buffer()
                    .and_then(|b| b.meta::<AudioLevelMeta>())
                    .map(|m| m.level());
                *measured_level.lock().unwrap() = level.unwrap_or(u8::MAX);
                gst::PadProbeReturn::Ok
            });
        let encoder_input = pad(&chain.elements[3], "sink").unwrap();
        let seen = Arc::clone(&levels);
        encoder_input.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            if let Some(buffer) = info.buffer() {
                let metas = buffer.iter_meta::<AudioLevelMeta>().count();
                let level = buffer
                    .meta::<AudioLevelMeta>()
                    .map_or(u8::MAX, |m| m.level());
                seen.lock()
                    .unwrap()
                    .push((*before.lock().unwrap(), level, metas));
            }
            gst::PadProbeReturn::Ok
        });
        graph.set_state(gst::State::Playing).unwrap();
        let mut packets = Vec::new();
        while let Ok(sample) = sink.pull_sample() {
            let buffer = sample.buffer().unwrap();
            let readable = rtp::RTPBuffer::from_buffer_readable(buffer).unwrap();
            let level = readable
                .extension_onebyte_header(AUDIO_LEVEL_EXTENSION_ID, 0)
                .map_or(u8::MAX, |bytes| bytes[0] & 0x7f);
            packets.push(Sent {
                seq: readable.seq(),
                timestamp: readable.timestamp(),
                level,
                payload_bytes: readable.payload_size() as usize,
            });
        }
        graph.set_state(gst::State::Null).unwrap();
        let levels = levels.lock().unwrap().clone();
        (packets, levels)
    }

    #[test]
    fn a_closed_valve_sends_silence_measured_as_silence_while_the_microphone_reads_its_level() {
        let (packets, levels) = run(|_| CLOSED);
        assert!(
            levels.iter().all(|&(_, _, metas)| metas == 1),
            "one level meta each"
        );
        assert!(
            levels.iter().all(|&(before, _, _)| before < 20),
            "the tone is measured"
        );
        assert!(
            levels.iter().all(|&(_, after, _)| after == 127),
            "silence is sent"
        );
        assert!(
            packets.iter().all(|packet| packet.level == 127),
            "{packets:?}"
        );
    }

    #[test]
    fn opening_and_closing_never_breaks_the_stream() {
        // Open for buffers 20 to 39 of 60.
        let (packets, levels) = run(|at| {
            if (20..40).contains(&at) {
                MicGate::OPEN
            } else {
                CLOSED
            }
        });
        // 600 ms in 20 ms frames, and one more as the stream ends: Opus looks 6.5 ms ahead, so
        // its first frame is that much short and the end flushes what it held back.
        assert_eq!(packets.len(), 31, "one packet per 20 ms: {packets:?}");
        for pair in packets.windows(2) {
            assert_eq!(pair[1].seq, pair[0].seq.wrapping_add(1), "{pair:?}");
        }
        for pair in packets[1..].windows(2) {
            assert_eq!(
                pair[1].timestamp,
                pair[0].timestamp.wrapping_add(960),
                "no gap across opening and closing: {pair:?}"
            );
        }
        let sent: Vec<bool> = levels.iter().map(|&(_, after, _)| after < 127).collect();
        assert_eq!(sent.iter().filter(|&&loud| loud).count(), 20, "{sent:?}");
        assert!(
            sent[20..40].iter().all(|&loud| loud),
            "sent exactly while open"
        );
        let loud_packets = packets.iter().filter(|packet| packet.level < 127).count();
        assert!((10..=11).contains(&loud_packets), "{packets:?}");
        assert!(packets.iter().all(|packet| packet.payload_bytes > 0));
    }
}
