//! The synthetic host the voice recorder's tests record from: live tones at half scale for
//! microphones (each remembered, to see what is open and where), a speaker that discards.
#![allow(dead_code, reason = "each test binary uses part of it")]

use gst::prelude::*;
use gstreamer as gst;
use papo_call::{GstreamerMediaFactory, MediaDevices, ReceiveSlots};
use papo_sdk::{RecorderLease, RecorderSettings, SinkProbe, VoiceRecorder, recording_sink};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Microphones that are live tones at half scale; an exclusive host's can't be open twice. The
/// speaker discards what it plays.
#[derive(Default)]
pub struct Host {
    pub exclusive: bool,
    pub without_microphone: bool,
    pub microphones: Mutex<Vec<gst::glib::WeakRef<gst::Element>>>,
}

impl Host {
    /// The microphones still open, with the graph each sits in.
    pub fn open_microphones(&self) -> Vec<Option<gst::Object>> {
        self.microphones
            .lock()
            .unwrap()
            .iter()
            .filter_map(gst::glib::WeakRef::upgrade)
            .filter(|mic| mic.current_state() != gst::State::Null)
            .map(|mic| mic.parent())
            .collect()
    }

    pub fn newest_microphone(&self) -> Option<gst::Element> {
        self.microphones.lock().unwrap().last()?.upgrade()
    }
}

impl MediaDevices for Host {
    fn microphone(&self) -> Option<gst::Element> {
        if self.without_microphone || (self.exclusive && !self.open_microphones().is_empty()) {
            return None;
        }
        let tone = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property("volume", 0.5f64)
            .build()
            .ok()?;
        self.microphones.lock().unwrap().push(tone.downgrade());
        Some(tone)
    }

    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .ok()
    }
}

pub const SETTINGS: RecorderSettings = RecorderSettings {
    input_volume_percent: 100,
    noise_suppression: false,
    noise_suppression_level: papo_sdk::NoiseSuppressionLevel::Low,
};

pub const BUDGET: u64 = 8 << 20;

pub fn factory(host: &Arc<Host>) -> GstreamerMediaFactory {
    papo_call::init_gstreamer().unwrap();
    GstreamerMediaFactory::new(host.clone(), ReceiveSlots::default())
}

pub fn start(factory: &GstreamerMediaFactory) -> (Box<dyn RecorderLease>, SinkProbe) {
    let (sink, probe) = recording_sink(BUDGET);
    let lease = factory
        .record(SETTINGS, sink)
        .expect("the recording starts");
    (lease, probe)
}

/// Waits up to 2 s for `condition`.
pub fn eventually(mut condition: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    condition()
}
