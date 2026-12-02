//! What of the open microphone the call sends (the SDK's [`MicGate`]): push to talk, and voice
//! activity's manual sensitivity. A valve (a `volume` muted while closed) sits on the send line
//! between two `level`s (`mic.rs`): the first measures what the microphone gives (the Test
//! microphone's meter, and voice activity's measure), the second what is sent, so the RFC 6464
//! level, and the speaking ring others see, say silence while the valve is closed. Closed, the
//! line goes on with silence, so Opus, RTP timing and the stream never stop; the device, its
//! processing and the echo canceller run on untouched, so opening sends at once.
//!
//! The SDK's gate is applied the moment the lease hears it ([`TransmissionGate::set`]), ahead
//! of any command waiting in the engine's queue: a release must not wait behind a device being
//! reopened. With a sensitivity, each buffer is judged by its own level as it leaves the first
//! `level`, before it reaches the valve: sound above the mark opens at once, and the valve stays
//! open for [`VOICE_HOLD`] after the last such sound, so the quiet ends and gaps of speech go
//! with it. Owns the valve's state; the line's layout is `mic.rs`'s.

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_audio::AudioLevelMeta;
use papo_sdk::MicGate;
use std::sync::{Arc, Mutex, PoisonError};

/// How long voice activity keeps sending after the last sound above the mark.
pub(crate) const VOICE_HOLD: gst::ClockTime = gst::ClockTime::from_mseconds(400);

/// The valve's state and the element it mutes, shared by the lease (the SDK's gate) and the
/// line's streaming thread (each buffer's level).
#[derive(Clone)]
pub(crate) struct TransmissionGate {
    shared: Arc<Mutex<Shared>>,
}

struct Shared {
    judge: Judge,
    /// The `volume` that mutes the line, once the line is built.
    valve: Option<gst::Element>,
    /// What the valve does now.
    passing: bool,
}

impl TransmissionGate {
    /// A gate that starts as `initial` says, before the line exists.
    pub fn new(initial: MicGate) -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared {
                judge: Judge::new(initial),
                valve: None,
                passing: initial.open && initial.threshold_dbov.is_none(),
            })),
        }
    }

    /// The SDK's gate, applied at once. With a sensitivity the next buffer decides.
    pub fn set(&self, gate: MicGate) {
        let mut shared = self.lock();
        shared.judge.asked(gate);
        let passing = shared.judge.passing_now();
        shared.pass(passing);
    }

    /// The line's valve and the pad where the microphone's own level passes, upstream of it.
    pub fn attach(&self, valve: &gst::Element, measured: &gst::Pad) {
        {
            let mut shared = self.lock();
            valve.set_property("mute", !shared.passing);
            shared.valve = Some(valve.clone());
        }
        let gate = self.clone();
        measured.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            if let Some(buffer) = info.buffer() {
                let level = buffer.meta::<AudioLevelMeta>().map(|meta| meta.level());
                let end = buffer
                    .pts()
                    .map(|start| start + buffer.duration().unwrap_or(gst::ClockTime::ZERO));
                gate.measured(level, end);
            }
            gst::PadProbeReturn::Ok
        });
    }

    /// A buffer with `level` (dB below the overload point) that ends at `end` is on its way to
    /// the valve: the valve is set for it.
    fn measured(&self, level: Option<u8>, end: Option<gst::ClockTime>) {
        let mut shared = self.lock();
        let passing = shared.judge.buffer(level, end);
        shared.pass(passing);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Shared {
    fn pass(&mut self, passing: bool) {
        if passing == self.passing {
            return;
        }
        self.passing = passing;
        if let Some(valve) = &self.valve {
            valve.set_property("mute", !passing);
        }
    }
}

/// Whether the valve passes each buffer: closed while the SDK's gate is; with a sensitivity,
/// open from a buffer above it until `VOICE_HOLD` after the last one. Pure, for its tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Judge {
    gate: MicGate,
    /// Voice activity: until when the last loud buffer keeps the valve open.
    heard_until: Option<gst::ClockTime>,
}

impl Judge {
    fn new(gate: MicGate) -> Self {
        Self {
            gate,
            heard_until: None,
        }
    }

    fn asked(&mut self, gate: MicGate) {
        // A new mark judges anew: nothing heard under the old one keeps the valve open.
        if gate != self.gate {
            self.heard_until = None;
        }
        self.gate = gate;
    }

    /// Whether the valve passes before the next buffer is judged.
    fn passing_now(&self) -> bool {
        self.gate.open && (self.gate.threshold_dbov.is_none() || self.heard_until.is_some())
    }

    fn buffer(&mut self, level_below: Option<u8>, end: Option<gst::ClockTime>) -> bool {
        if !self.gate.open {
            return false;
        }
        let Some(threshold) = self.gate.threshold_dbov else {
            return true;
        };
        let loud = level_below
            .and_then(|below| i8::try_from(below.min(127)).ok())
            .is_some_and(|below| -below >= threshold);
        match end {
            Some(end) if loud => {
                self.heard_until = Some(end + VOICE_HOLD);
                true
            }
            Some(end) => {
                // Held from the loud buffer's end, which is never more than `VOICE_HOLD` before
                // the hold's end: a time further back means the line's times started over.
                let held = self
                    .heard_until
                    .is_some_and(|until| end <= until && end + VOICE_HOLD >= until);
                if !held {
                    self.heard_until = None;
                }
                held
            }
            // A buffer without a time can't be held for: only its own level counts.
            None => loud,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> Option<gst::ClockTime> {
        Some(gst::ClockTime::from_mseconds(value))
    }

    const MARK: MicGate = MicGate {
        open: true,
        threshold_dbov: Some(-40),
    };

    #[test]
    fn a_closed_gate_passes_nothing_however_loud() {
        let mut judge = Judge::new(MicGate {
            open: false,
            threshold_dbov: None,
        });
        assert!(!judge.passing_now());
        assert!(!judge.buffer(Some(0), ms(10)));
        judge.asked(MicGate::OPEN);
        assert!(judge.passing_now());
        assert!(
            judge.buffer(Some(127), ms(20)),
            "silence too, as the line sends"
        );
    }

    #[test]
    fn sound_above_the_mark_opens_at_once_and_holds_after_it() {
        let mut judge = Judge::new(MARK);
        assert!(!judge.passing_now());
        assert!(!judge.buffer(Some(60), ms(10)), "−60 dBov is under −40");
        assert!(
            judge.buffer(Some(30), ms(20)),
            "the first loud buffer is sent"
        );
        assert!(judge.buffer(Some(60), ms(20 + 400)), "held up to 400 ms");
        assert!(!judge.buffer(Some(60), ms(20 + 410)), "then closed");
        assert!(!judge.buffer(Some(60), ms(1000)));
        assert!(judge.buffer(Some(40), ms(1010)), "−40 is at the mark: sent");
        assert!(
            !judge.buffer(Some(60), ms(5)),
            "times that start over hold nothing"
        );
    }

    /// The level of each 10 ms buffer of `speech` (a WAV file) mixed with pink noise `noise`
    /// (its volume, `0.0` for none), as the line's first `level` measures it: `(end, level)`.
    fn levels(speech: &str, speech_volume: f64, noise: f64) -> Vec<(gst::ClockTime, u8)> {
        gst::init().unwrap();
        let description = format!(
            "audiomixer name=mix output-buffer-duration=10000000 ! {caps} ! level name=measure \
             ! appsink name=out sync=false \
             filesrc location={speech} ! wavparse ! audioconvert ! audioresample \
             ! volume volume={speech_volume} ! {caps} ! mix. \
             audiotestsrc wave=pink-noise volume={noise} samplesperbuffer=480 ! {caps} ! mix.",
            caps = "audio/x-raw,format=S16LE,layout=interleaved,rate=48000,channels=2",
        );
        let graph = gst::parse::launch(&description)
            .unwrap()
            .downcast::<gst::Pipeline>()
            .unwrap();
        let measure = graph.by_name("measure").unwrap();
        measure.set_property("audio-level-meta", true);
        measure.set_property("post-messages", false);
        let sink = graph
            .by_name("out")
            .unwrap()
            .downcast::<gstreamer_app::AppSink>()
            .unwrap();
        graph.set_state(gst::State::Playing).unwrap();
        let mut levels = Vec::new();
        // The noise never ends: stop past the recording (15 s; the one measured is 13.5 s).
        let until = gst::ClockTime::from_seconds(15);
        while let Ok(sample) = sink.pull_sample() {
            let buffer = sample.buffer().unwrap();
            let end = buffer.pts().unwrap() + buffer.duration().unwrap();
            let level = buffer.meta::<AudioLevelMeta>().unwrap().level();
            levels.push((end, level));
            if end > until {
                break;
            }
        }
        graph.set_state(gst::State::Null).unwrap();
        levels
    }

    /// How a manual sensitivity treats speech, measured on a recording: share of speech sent,
    /// how late each word's onset is sent after a pause, and how much of a noise-only stretch
    /// opens it. Needs `PAPO_SPEECH_WAV` (48 kHz speech with pauses); prints a table.
    #[test]
    #[ignore = "a measurement on a speech recording the repository doesn't hold"]
    fn sensitivity_on_speech() {
        let Ok(speech) = std::env::var("PAPO_SPEECH_WAV") else {
            panic!("set PAPO_SPEECH_WAV");
        };
        let clean = levels(&speech, 0.25, 0.0);
        // Speech: buffers louder than −55 dBov in the clean recording; an onset is speech after
        // at least 200 ms without.
        let speaking: Vec<bool> = clean.iter().map(|&(_, level)| level <= 55).collect();
        let total = speaking.iter().filter(|&&on| on).count();
        let loudest = clean.iter().map(|&(_, level)| level).min().unwrap();
        println!("speech: {total} buffers of 10 ms, loudest −{loudest} dBov");
        for noise in [0.0, 0.003, 0.01] {
            let mixed = levels(&speech, 0.25, noise);
            let quiet = levels(&speech, 0.0, noise);
            let noise_level = quiet
                .iter()
                .map(|&(_, level)| u32::from(level))
                .sum::<u32>()
                / u32::try_from(quiet.len()).unwrap();
            for threshold in [-60i8, -52, -45, -40, -35] {
                let gate = MicGate {
                    open: true,
                    threshold_dbov: Some(threshold),
                };
                let mut judge = Judge::new(gate);
                let passed: Vec<bool> = mixed
                    .iter()
                    .map(|&(end, level)| judge.buffer(Some(level), Some(end)))
                    .collect();
                let sent = speaking
                    .iter()
                    .zip(&passed)
                    .filter(|&(&on, &pass)| on && pass)
                    .count();
                let mut lateness = Vec::new();
                let mut silent_run = 20;
                for (at, &on) in speaking.iter().enumerate() {
                    if on && silent_run >= 20 {
                        let late = passed[at..]
                            .iter()
                            .zip(&speaking[at..])
                            .take_while(|&(&pass, &on)| !pass && on)
                            .count();
                        lateness.push(late * 10);
                    }
                    silent_run = if on { 0 } else { silent_run + 1 };
                }
                lateness.sort_unstable();
                let mut judge = Judge::new(gate);
                let opened = quiet
                    .iter()
                    .filter(|&&(end, level)| judge.buffer(Some(level), Some(end)))
                    .count();
                println!(
                    "noise −{noise_level} dBov, mark {threshold} dBov: speech sent {:.1} %, \
                     onsets {} late p50 {} ms max {} ms, noise alone opens {:.1} %",
                    100.0 * sent as f64 / total as f64,
                    lateness.len(),
                    lateness[lateness.len() / 2],
                    lateness[lateness.len() - 1],
                    100.0 * opened as f64 / quiet.len() as f64,
                );
            }
        }
    }

    #[test]
    fn a_new_mark_or_a_closed_gate_drops_what_was_heard() {
        let mut judge = Judge::new(MARK);
        assert!(judge.buffer(Some(10), ms(10)));
        judge.asked(MicGate {
            open: true,
            threshold_dbov: Some(-20),
        });
        assert!(!judge.passing_now());
        assert!(
            !judge.buffer(Some(30), ms(20)),
            "under the new mark, not held"
        );
        judge.asked(MicGate {
            open: false,
            threshold_dbov: Some(-20),
        });
        assert!(!judge.buffer(Some(0), ms(30)));
    }
}
