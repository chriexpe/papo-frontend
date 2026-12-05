//! How loud a line's sound is, as it is sent: the RFC 6464 level that `level` puts on each
//! buffer (the buffer's power in dBov, the RFC's dB below the overload point, 0 to 127). Read
//! from a pad only while someone watches it, so a line nobody watches pays nothing. A level no
//! buffer has renewed for `STALE_AFTER` reads as none: a line that stopped (an unplugged
//! device, a failed graph, a call's line not yet sending) never shows its last sound. Who
//! watches, and when, is `microphone_test.rs`'s.

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_audio::AudioLevelMeta;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// What the level reads before any buffer passed.
const NOTHING_YET: u8 = u8::MAX;

/// How long a level lasts without a buffer renewing it.
const STALE_AFTER: Duration = Duration::from_millis(200);

/// The level of the sound passing a pad, while this lives.
pub(crate) struct SendLevel {
    pad: gst::Pad,
    probe: Option<gst::PadProbeId>,
    /// The last buffer's level, in dB below the overload point; `NOTHING_YET` before the first.
    latest_db_below: Arc<AtomicU8>,
    /// The loudest (minimum dB below overload) buffer seen since the last [`SendLevel::dbov`]
    /// read, so a 50 ms meter poll doesn't blink to empty if a single 10 ms slice dipped.
    period_min_db_below: Arc<AtomicU8>,
    /// How many buffers carried a level so far.
    renewals: Arc<AtomicU64>,
    /// The renewals seen at the last read, and when they last moved.
    seen: (u64, Instant),
}

impl SendLevel {
    /// Watches the levels on buffers passing `pad`, downstream of a `level` that writes them.
    pub fn watch(pad: &gst::Pad) -> Self {
        let latest_db_below = Arc::new(AtomicU8::new(NOTHING_YET));
        let period_min_db_below = Arc::new(AtomicU8::new(NOTHING_YET));
        let renewals = Arc::new(AtomicU64::new(0));
        let (written, peak, renewed) = (
            Arc::clone(&latest_db_below),
            Arc::clone(&period_min_db_below),
            Arc::clone(&renewals),
        );
        let probe = pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            if let Some(level) = info
                .buffer()
                .and_then(|buffer| buffer.meta::<AudioLevelMeta>())
            {
                let below = level.level().min(127);
                written.store(below, Ordering::Relaxed);
                peak.fetch_min(below, Ordering::Relaxed);
                renewed.fetch_add(1, Ordering::Release);
            }
            gst::PadProbeReturn::Ok
        });
        Self {
            pad: pad.clone(),
            probe,
            latest_db_below,
            period_min_db_below,
            renewals,
            seen: (0, Instant::now()),
        }
    }

    /// The peak level in dBov (0 at the overload point, −127 for silence) since the previous read;
    /// none before any sound passed, or once no buffer renewed it for `STALE_AFTER`.
    pub fn dbov(&mut self) -> Option<i8> {
        let renewals = self.renewals.load(Ordering::Acquire);
        if renewals != self.seen.0 {
            self.seen = (renewals, Instant::now());
        }
        if renewals == 0 || self.seen.1.elapsed() > STALE_AFTER {
            return None;
        }
        let period = self.period_min_db_below.swap(NOTHING_YET, Ordering::AcqRel);
        let below = if period == NOTHING_YET {
            self.latest_db_below.load(Ordering::Relaxed)
        } else {
            period
        };
        Some(-i8::try_from(below.min(127)).unwrap_or(i8::MAX))
    }
}

impl Drop for SendLevel {
    fn drop(&mut self) {
        if let Some(probe) = self.probe.take() {
            self.pad.remove_probe(probe);
        }
    }
}

/// A `level` that writes each buffer's RFC 6464 level, posting nothing.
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
        let mut watched = SendLevel::watch(&level.static_pad("src").unwrap());
        assert_eq!(watched.dbov(), None, "nothing before the first buffer");
        graph.set_state(gst::State::Playing).unwrap();
        graph
            .bus()
            .unwrap()
            .timed_pop_filtered(gst::ClockTime::from_seconds(5), &[gst::MessageType::Eos])
            .unwrap();
        graph.set_state(gst::State::Null).unwrap();
        let read = watched.dbov();
        std::thread::sleep(STALE_AFTER + Duration::from_millis(50));
        assert_eq!(watched.dbov(), None, "the line stopped");
        read
    }

    #[test]
    fn a_tone_reads_its_level_and_half_as_loud_reads_6_db_less() {
        let half = tone_dbov(0.5).unwrap();
        assert!((-10..=-7).contains(&half), "{half}");
        let quarter = tone_dbov(0.25).unwrap();
        assert!((5..=7).contains(&(half - quarter)), "{half} then {quarter}");
    }

    #[test]
    fn peak_within_a_read_window_does_not_blink_on_a_single_quiet_slice_and_clears_on_silence() {
        gst::init().unwrap();
        let pad = gst::Pad::builder(gst::PadDirection::Src).build();
        let mut watched = SendLevel::watch(&pad);
        // Simulate 4 loud 10 ms buffers and 1 quiet/gap buffer arriving between 50 ms polls.
        watched.latest_db_below.store(127, Ordering::Relaxed);
        watched.period_min_db_below.fetch_min(18, Ordering::Relaxed);
        watched
            .period_min_db_below
            .fetch_min(127, Ordering::Relaxed);
        watched.renewals.fetch_add(5, Ordering::Release);
        assert_eq!(watched.dbov(), Some(-18), "keeps the window peak");

        // Next window carries only silence: drops immediately without stale hold.
        watched.latest_db_below.store(127, Ordering::Relaxed);
        watched
            .period_min_db_below
            .fetch_min(127, Ordering::Relaxed);
        watched.renewals.fetch_add(5, Ordering::Release);
        assert_eq!(watched.dbov(), Some(-127), "silence reads quiet at once");
    }
}
