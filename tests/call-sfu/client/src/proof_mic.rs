//! The push-to-talk proof's microphone (`ptt_proof.rs`): a live tone (or noise) whose loudness
//! the proof sets, or a speech recording played in real time, counting how often it is opened.
//! Nothing physical is opened.

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
use papo_call::MediaDevices;
use papo_sdk::CameraFacing;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering},
    },
    time::Duration,
};

/// 10 ms of 48 kHz stereo 16-bit sound.
const FRAME_SAMPLES: usize = 480 * 2;

pub(super) struct ProofMic {
    pub(super) opened: AtomicUsize,
    tone: Mutex<Option<gst::Element>>,
    /// Opened as the recording at this path (a 48 kHz stereo 16-bit WAV) when set.
    speech: Mutex<Option<PathBuf>>,
    /// When the recording's first sound was handed over, Unix nanoseconds; `0` before.
    pub(super) speech_started_ns: Arc<AtomicI64>,
    /// Set when the proof is done: a recording's feeder stops.
    stop: Arc<AtomicBool>,
}

impl ProofMic {
    pub(super) fn new() -> Self {
        Self {
            opened: AtomicUsize::new(0),
            tone: Mutex::new(None),
            speech: Mutex::new(None),
            speech_started_ns: Arc::new(AtomicI64::new(0)),
            stop: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The tone's (or noise's) volume, live.
    pub(super) fn loudness(&self, volume: f64) {
        if let Some(tone) = self.tone().as_ref() {
            tone.set_property("volume", volume);
        }
    }

    /// The tone becomes `wave` (`sine`, `pink-noise`), live.
    pub(super) fn wave(&self, wave: &str) {
        if let Some(tone) = self.tone().as_ref() {
            tone.set_property_from_str("wave", wave);
        }
    }

    /// The next opening plays `recording` instead of the tone.
    pub(super) fn speak(&self, recording: PathBuf) {
        *self.speech.lock().unwrap_or_else(PoisonError::into_inner) = Some(recording);
    }

    fn tone(&self) -> std::sync::MutexGuard<'_, Option<gst::Element>> {
        self.tone.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for ProofMic {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl MediaDevices for ProofMic {
    fn microphone(&self) -> Option<gst::Element> {
        self.opened.fetch_add(1, Ordering::Relaxed);
        let speech = self
            .speech
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(path) = speech {
            return play(&path, &self.speech_started_ns, &self.stop);
        }
        let tone = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property("freq", 1000.0f64)
            .property("volume", 0.3f64)
            .build()
            .ok()?;
        *self.tone() = Some(tone.clone());
        Some(tone)
    }

    fn camera(&self, _: CameraFacing) -> Option<gst::Element> {
        None
    }

    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .ok()
    }
}

/// The samples of a 48 kHz stereo 16-bit WAV, interleaved.
pub(super) fn wav_samples(path: &PathBuf) -> Option<Vec<i16>> {
    let bytes = std::fs::read(path).ok()?;
    let data = bytes.windows(4).position(|window| window == b"data")?;
    let samples = bytes.get(data + 8..)?;
    Some(
        samples
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect(),
    )
}

/// A live source playing the recording at `path` in real time, once, then silence.
fn play(
    path: &PathBuf,
    started_ns: &Arc<AtomicI64>,
    stop: &Arc<AtomicBool>,
) -> Option<gst::Element> {
    let samples = wav_samples(path)?;
    let source = app::AppSrc::builder()
        .is_live(true)
        .do_timestamp(true)
        .format(gst::Format::Time)
        .caps(
            &gst::Caps::builder("audio/x-raw")
                .field("format", "S16LE")
                .field("layout", "interleaved")
                .field("rate", 48_000i32)
                .field("channels", 2i32)
                .build(),
        )
        .build();
    let (feeding, started_ns, stop) = (source.clone(), Arc::clone(started_ns), Arc::clone(stop));
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        started_ns.store(super::upstream_log::now_ns(), Ordering::Release);
        let silence = vec![0i16; FRAME_SAMPLES];
        let frames = samples
            .chunks(FRAME_SAMPLES)
            .chain(std::iter::repeat(&silence[..]));
        for (index, frame) in frames.enumerate() {
            if stop.load(Ordering::Acquire) {
                return;
            }
            let bytes: Vec<u8> = frame
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect();
            if feeding.push_buffer(gst::Buffer::from_slice(bytes)).is_err() {
                return;
            }
            let due = Duration::from_millis(10 * (index as u64 + 1));
            std::thread::sleep(due.saturating_sub(start.elapsed()));
        }
    });
    Some(source.upcast())
}
