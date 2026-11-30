//! How loud a line's sound is, as it is sent: the RFC 6464 level that `level` puts on each
//! buffer (every 20 ms: the sound's power in dBov, the RFC's dB below the overload point, 0 to
//! 127). Read from a pad
//! only while someone watches it, so a line nobody watches pays nothing. Who watches, and when,
//! is `microphone_test.rs`'s.

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_audio::AudioLevelMeta;
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

/// What the level reads before any buffer passed.
const NOTHING_YET: u8 = u8::MAX;

/// The level of the sound passing a pad, while this lives.
pub(crate) struct SendLevel {
    pad: gst::Pad,
    probe: Option<gst::PadProbeId>,
    /// The last buffer's level, in dB below the overload point; `NOTHING_YET` before the first.
    latest: Arc<AtomicU8>,
}

impl SendLevel {
    /// Watches the levels on buffers passing `pad`, downstream of a `level` that writes them.
    pub fn watch(pad: &gst::Pad) -> Self {
        let latest = Arc::new(AtomicU8::new(NOTHING_YET));
        let written = Arc::clone(&latest);
        let probe = pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            if let Some(level) = info
                .buffer()
                .and_then(|buffer| buffer.meta::<AudioLevelMeta>())
            {
                written.store(level.level(), Ordering::Relaxed);
            }
            gst::PadProbeReturn::Ok
        });
        Self {
            pad: pad.clone(),
            probe,
            latest,
        }
    }

    /// The latest level in dBov (0 at the overload point, −127 for silence); none before any
    /// sound passed.
    pub fn dbov(&self) -> Option<i8> {
        let below = self.latest.load(Ordering::Relaxed);
        (below != NOTHING_YET).then(|| -i8::try_from(below.min(127)).unwrap_or(i8::MAX))
    }
}

impl Drop for SendLevel {
    fn drop(&mut self) {
        if let Some(probe) = self.probe.take() {
            self.pad.remove_probe(probe);
        }
    }
}

/// A `level` that writes each buffer's RFC 6464 level every 20 ms, posting nothing.
pub(crate) fn level_writer() -> crate::pipeline::MediaResult<gst::Element> {
    let level = crate::pipeline::element("level")?;
    level.set_property("audio-level-meta", true);
    level.set_property("post-messages", false);
    level.set_property("interval", 20_000_000u64);
    Ok(level)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The level a tone of `amplitude` (of full scale) reads.
    fn tone_dbov(amplitude: f64) -> Option<i8> {
        gst::init().unwrap();
        let graph = gst::Pipeline::new();
        let tone = gst::ElementFactory::make("audiotestsrc")
            .property("volume", amplitude)
            .property("num-buffers", 20i32)
            .build()
            .unwrap();
        let level = level_writer().unwrap();
        let sink = gst::ElementFactory::make("fakesink").build().unwrap();
        graph.add_many([&tone, &level, &sink]).unwrap();
        gst::Element::link_many([&tone, &level, &sink]).unwrap();
        let watched = SendLevel::watch(&level.static_pad("src").unwrap());
        assert_eq!(watched.dbov(), None, "nothing before the first buffer");
        graph.set_state(gst::State::Playing).unwrap();
        graph
            .bus()
            .unwrap()
            .timed_pop_filtered(gst::ClockTime::from_seconds(5), &[gst::MessageType::Eos])
            .unwrap();
        graph.set_state(gst::State::Null).unwrap();
        watched.dbov()
    }

    #[test]
    fn a_tone_reads_its_level_and_half_as_loud_reads_6_db_less() {
        let half = tone_dbov(0.5).unwrap();
        assert!((-10..=-7).contains(&half), "{half}");
        let quarter = tone_dbov(0.25).unwrap();
        assert!((5..=7).contains(&(half - quarter)), "{half} then {quarter}");
    }
}
