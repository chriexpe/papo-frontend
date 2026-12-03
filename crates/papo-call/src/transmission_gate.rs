//! What of the open microphone the call sends (the SDK's [`MicGate`]): push to talk, and voice
//! activity's speech or manual sensitivity. A valve (a `volume` muted while closed) sits on the
//! send line between two `level`s (`mic.rs`): the first measures what the microphone gives (the
//! Test microphone's meter, and the sensitivity's measure), the second what is sent, so the
//! RFC 6464 level, and the speaking ring others see, say silence while the valve is closed.
//! Closed, the line goes on with silence, so Opus, RTP timing and the stream never stop; the
//! device, its processing and the echo canceller run on untouched, so opening sends at once.
//!
//! The SDK's gate is applied the moment the lease hears it ([`TransmissionGate::set`]), ahead
//! of any command waiting in the engine's queue: a release must not wait behind a device being
//! reopened. Voice activity judges each buffer as it leaves the first `level`, before it reaches
//! the valve: by its own level against the mark, or by what the capture's processor last said
//! of speech (`webrtcdsp`'s detector, heard from the bus: [`TransmissionGate::voice_activity`],
//! only from the processor open now). Speech or sound above the mark opens at once, and the
//! valve stays open for [`VOICE_HOLD`] after it, so the quiet ends and gaps of speech go with
//! it. With no detector (processing can't run or failed, or this `webrtcdsp` has none), speech
//! mode sends everything. Owns
//! the valve's state; the line's layout is `mic.rs`'s.

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_audio::AudioLevelMeta;
use papo_sdk::{MicGate, Sends};
use std::sync::{Arc, Mutex, PoisonError};

/// How long voice activity keeps sending after the last speech or sound above the mark.
pub(crate) const VOICE_HOLD: gst::ClockTime = gst::ClockTime::from_mseconds(400);

/// The name of the message `webrtcdsp`'s detector posts as speech starts and stops, and its
/// field.
pub(crate) const VOICE_ACTIVITY: &str = "voice-activity";
const HAS_VOICE: &str = "stream-has-voice";

/// The valve's state and the element it mutes, shared by the lease (the SDK's gate), the line's
/// streaming thread (each buffer) and the bus (the detector).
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
    /// The processor whose detector is heard: the open capture's.
    detector: Option<gst::Object>,
}

impl TransmissionGate {
    /// A gate that starts as `initial` says, before the line exists.
    pub fn new(initial: MicGate) -> Self {
        let judge = Judge::new(initial);
        Self {
            shared: Arc::new(Mutex::new(Shared {
                passing: judge.passing_now(),
                judge,
                valve: None,
                detector: None,
            })),
        }
    }

    /// The SDK's gate, applied at once. Voice activity's next buffer decides.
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

    /// The open capture's processor, whose detector says what is speech from now on; `None`
    /// while no processor runs (speech mode then sends everything). A new one has heard no
    /// speech yet.
    pub fn detect_with(&self, processor: Option<&gst::Element>) {
        let processor = processor.map(|element| element.clone().upcast::<gst::Object>());
        let mut shared = self.lock();
        if shared.detector == processor {
            return;
        }
        shared.judge.detector(processor.is_some());
        shared.detector = processor;
        let passing = shared.judge.passing_now();
        shared.pass(passing);
    }

    /// A message on the call's bus: if it is the detector of the processor open now saying
    /// whether it hears speech, the next buffer is judged by it.
    pub fn voice_activity(&self, source: Option<&gst::Object>, message: &gst::StructureRef) {
        if message.name() != VOICE_ACTIVITY {
            return;
        }
        let Ok(has_voice) = message.get::<bool>(HAS_VOICE) else {
            return;
        };
        let mut shared = self.lock();
        if source.is_some() && shared.detector.as_ref() == source {
            shared.judge.speech(has_voice);
        }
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

/// Whether the valve passes each buffer: closed while the SDK's gate is; in voice activity,
/// open from speech (or a buffer above the mark) until `VOICE_HOLD` after it. Pure, for its
/// tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Judge {
    gate: MicGate,
    /// What the detector last said; `None` while there is no detector.
    speech: Option<bool>,
    /// Voice activity: until when the last speech, or loud buffer, keeps the valve open.
    heard_until: Option<gst::ClockTime>,
}

impl Judge {
    fn new(gate: MicGate) -> Self {
        Self {
            gate,
            speech: None,
            heard_until: None,
        }
    }

    fn asked(&mut self, gate: MicGate) {
        // A new mode or mark judges anew: nothing heard before keeps the valve open.
        if gate != self.gate {
            self.heard_until = None;
        }
        self.gate = gate;
    }

    /// A detector came (it has heard nothing yet) or went. Speech heard just before is still held
    /// for: a processor renewed mid-word doesn't cut it.
    fn detector(&mut self, present: bool) {
        self.speech = present.then_some(false);
    }

    /// The detector says whether it hears speech now.
    fn speech(&mut self, has_voice: bool) {
        if self.speech.is_some() {
            self.speech = Some(has_voice);
        }
    }

    /// Whether the valve passes before the next buffer is judged.
    fn passing_now(&self) -> bool {
        self.gate.open
            && match self.gate.sends {
                Sends::Speech => {
                    self.speech.is_none_or(|speaking| speaking) || self.heard_until.is_some()
                }
                Sends::LouderThan { .. } => self.heard_until.is_some(),
                _ => true,
            }
    }

    fn buffer(&mut self, level_below: Option<u8>, end: Option<gst::ClockTime>) -> bool {
        if !self.gate.open {
            return false;
        }
        let heard = match self.gate.sends {
            Sends::Speech => match self.speech {
                Some(speaking) => speaking,
                // No detector: everything is sent.
                None => return true,
            },
            Sends::LouderThan { dbov } => level_below
                .and_then(|below| i8::try_from(below.min(127)).ok())
                .is_some_and(|below| -below >= dbov),
            _ => return true,
        };
        match end {
            Some(end) if heard => {
                self.heard_until = Some(end + VOICE_HOLD);
                true
            }
            Some(end) => {
                // Held from the heard buffer's end, which is never more than `VOICE_HOLD` before
                // the hold's end: a time further back means the line's times started over.
                let held = self
                    .heard_until
                    .is_some_and(|until| end <= until && end + VOICE_HOLD >= until);
                if !held {
                    self.heard_until = None;
                }
                held
            }
            // A buffer without a time can't be held for: only what it is counts.
            None => heard,
        }
    }
}

#[cfg(test)]
#[path = "transmission_gate_tests.rs"]
mod tests;
