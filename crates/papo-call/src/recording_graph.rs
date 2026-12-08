//! A voice recording's graph, a graph of its own, never a call's: the chosen microphone (on
//! Linux read through `pulsesrc` where it can be, `recording_source.rs`) through the capture
//! Test microphone uses (conversion, then noise suppression when on;
//! `capture.rs`), then the person's input volume, its level for the live display, and Opus in Ogg
//! into an app sink the recorder's thread reads (`voice_recorder.rs`).
//!
//! It has no transmission gate (push to talk, voice activity, release delay): what the
//! microphone hears is recorded. The microphone closes before the encoder drains: finishing
//! drops the capture first, so a call waiting for the device gets it at once, and then sends the
//! end of stream through the rest, which writes the last Opus packets and the final Ogg page.
//! Upstream tags are dropped before the encoder, so the file carries the encoder's vendor string
//! and nothing about the device or the system.

use crate::{
    MediaDevices,
    audio_processing::Processing,
    capture::Capture,
    device_route::DeviceRoute,
    mic::{gain, pcm_caps},
    pipeline::{Branch, MediaResult, element, filter, pad},
    recording_source,
    send_level::{SendLevel, level_writer},
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as gst_app;
use papo_sdk::{AudioDeviceKind, AudioProcessing, RecorderFailure, RecorderSettings};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// The encoder's rate; Opus always runs at 48 kHz.
const RATE_HZ: u64 = 48_000;

/// Mono voice at 32 kbit/s: about 240 kB a minute.
const BITRATE_BPS: i32 = 32_000;

/// Elements a recording needs beyond those a call already needs.
const ELEMENTS: [&str; 4] = ["opusenc", "oggmux", "appsink", "level"];

/// Whether this GStreamer can make a recording.
pub(crate) fn recording_available() -> bool {
    ELEMENTS
        .iter()
        .all(|name| gst::ElementFactory::find(name).is_some())
}

/// What the app sink gave.
pub(crate) enum Pulled {
    /// The next encoded bytes.
    Bytes(Vec<u8>),
    /// Nothing within the wait.
    Nothing,
    /// The end of the stream passed: everything was given.
    Ended,
}

pub(crate) struct RecordingGraph {
    graph: gst::Pipeline,
    /// Where the capture joins the line, and where finishing sends the end of stream.
    line_in: gst::Pad,
    output: gst_app::AppSink,
    level: SendLevel,
    /// Audio frames that reached the encoder: the recording's length.
    frames: Arc<AtomicU64>,
    /// The device; `None` once released.
    capture: Option<Capture>,
    /// Counted as a capture of the microphone outside calls while the device is open.
    held: Option<tokio::sync::OwnedSemaphorePermit>,
    _line: Branch,
}

impl RecordingGraph {
    /// Opens the chosen microphone (the default standing in for a missing one) into a new
    /// graph, playing. `None` when no microphone opened or a part couldn't be made.
    pub fn open(
        devices: &dyn MediaDevices,
        settings: RecorderSettings,
        held: tokio::sync::OwnedSemaphorePermit,
    ) -> Option<Self> {
        let graph = gst::Pipeline::new();
        let format = filter(&pcm_caps()).ok()?;
        let line_in = pad(&format, "sink").ok()?;
        let input_volume = element("volume").ok()?;
        input_volume.set_property("volume", gain(settings.input_volume_percent));
        let level = level_writer().ok()?;
        let level_out = pad(&level, "src").ok()?;
        let encoder = encoder().ok()?;
        let frames = count_frames(&pad(&encoder, "sink").ok()?);
        // The end of stream is sent from the thread that reads this sink, so nothing here may
        // wait for that thread: not the end of stream for the buffers before it (`wait-on-eos`),
        // nor the muxer's last pages for room (no bound; encoded voice is about 4 kB/s).
        let output = gst_app::AppSink::builder()
            .sync(false)
            .wait_on_eos(false)
            .build();
        let line = Branch::attach(
            &graph,
            vec![
                format,
                input_volume,
                level,
                element("audioconvert").ok()?,
                filter(&mono_caps()).ok()?,
                encoder,
                element("oggmux").ok()?,
                output.clone().upcast(),
            ],
            None,
            None,
        )
        .ok()?;
        let processing = Processing::without_call(AudioProcessing {
            echo_cancellation: false,
            noise_suppression: settings.noise_suppression,
            noise_suppression_level: settings.noise_suppression_level,
        });
        // A processor that fails is left out: the microphone matters more.
        let mut processor_failed = false;
        let capture = DeviceRoute::new(AudioDeviceKind::Microphone).open(devices, |source| {
            let source = recording_source::for_recording(source);
            Capture::open_into_pad(&graph, &line_in, source, &processing, &mut processor_failed)
        })?;
        if graph.set_state(gst::State::Playing).is_err() {
            let _ = graph.set_state(gst::State::Null);
            return None;
        }
        Some(Self {
            graph,
            line_in,
            output,
            level: SendLevel::watch(&level_out),
            frames,
            capture: Some(capture),
            held: Some(held),
            _line: line,
        })
    }

    /// The next encoded bytes, waiting `wait` at most.
    pub fn pull(&self, wait: Duration) -> Pulled {
        let timeout = gst::ClockTime::from_nseconds(u64::try_from(wait.as_nanos()).unwrap_or(0));
        match self.output.try_pull_sample(timeout) {
            Some(sample) => sample
                .buffer()
                .and_then(|buffer| buffer.map_readable().ok())
                .map_or(Pulled::Nothing, |bytes| Pulled::Bytes(bytes.to_vec())),
            None if self.output.is_eos() => Pulled::Ended,
            None => Pulled::Nothing,
        }
    }

    /// How much audio reached the encoder, in milliseconds.
    pub fn recorded_ms(&self) -> u64 {
        self.frames.load(Ordering::Relaxed) * 1_000 / RATE_HZ
    }

    /// The latest level in dBov, while the microphone is open.
    pub fn level_dbov(&mut self) -> Option<i8> {
        self.level.dbov()
    }

    /// Closes the microphone and lets the line finish: the encoder writes its last packets and
    /// the muxer its final page, then the app sink sees the end.
    pub fn finish(&mut self) {
        self.release_microphone();
        // Sent into the line where the capture was: the capture's thread is gone.
        if !self.line_in.send_event(gst::event::Eos::new()) {
            log::warn!("the recording's line refused its end");
        }
    }

    /// What failed, if the graph reported an error: the device while it is open, otherwise the
    /// encoding. Reads every message waiting.
    pub fn failure(&self) -> Option<RecorderFailure> {
        let bus = self.graph.bus()?;
        let mut failure = None;
        while let Some(message) = bus.pop() {
            if let gst::MessageView::Error(error) = message.view() {
                // An element already taken out (the released microphone, as it stops) no
                // longer counts.
                let gone = error
                    .src()
                    .is_some_and(|source| !source.has_as_ancestor(&self.graph));
                if gone {
                    continue;
                }
                let from_device = error.src().is_some_and(|source| {
                    self.capture
                        .as_ref()
                        .is_some_and(|capture| capture.owns(source))
                });
                failure.get_or_insert(if from_device {
                    RecorderFailure::DeviceFailed
                } else {
                    RecorderFailure::EncoderFailed
                });
            }
        }
        failure
    }

    fn release_microphone(&mut self) {
        // The device stops before the count says it is free.
        self.capture = None;
        self.held = None;
    }
}

impl Drop for RecordingGraph {
    fn drop(&mut self) {
        self.release_microphone();
        let _ = self.graph.set_state(gst::State::Null);
    }
}

fn mono_caps() -> gst::Caps {
    gst::Caps::builder("audio/x-raw")
        .field("format", "S16LE")
        .field("layout", "interleaved")
        .field("rate", 48_000i32)
        .field("channels", 1i32)
        .build()
}

fn encoder() -> MediaResult<gst::Element> {
    let encoder = element("opusenc")?;
    encoder.set_property("bitrate", BITRATE_BPS);
    encoder.set_property_from_str("audio-type", "voice");
    encoder.set_property_from_str("bitrate-type", "vbr");
    // Keep encoded packets on exact sample boundaries alongside the sample-clock
    // re-stamping on `encoder`'s sink pad.
    encoder.set_property("perfect-timestamp", true);
    // Nothing upstream (a device's name, a source's tags) reaches the file's comments.
    if let Ok(sink) = pad(&encoder, "sink") {
        sink.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, |_, info| {
            match info.event().map(|event| event.type_()) {
                Some(gst::EventType::Tag) => gst::PadProbeReturn::Drop,
                _ => gst::PadProbeReturn::Ok,
            }
        });
    }
    Ok(encoder)
}

/// Counts the mono 16-bit frames passing `pad` and stamps each buffer on a contiguous
/// sample clock starting at zero, so upstream arrival jitter or timestamp gaps never cause
/// `opusenc` or `oggmux` to jump Ogg granule positions or flag spurious discontinuities.
fn count_frames(pad: &gst::Pad) -> Arc<AtomicU64> {
    let frames = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&frames);
    let ns_per_sec = u128::from(gst::ClockTime::SECOND.nseconds());
    let rate = u128::from(RATE_HZ);
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        if let Some(buffer) = info.buffer_mut() {
            let samples = buffer.size() as u64 / 2;
            let start = counted.fetch_add(samples, Ordering::Relaxed);
            let pts_ns = u64::try_from(u128::from(start) * ns_per_sec / rate).unwrap_or(u64::MAX);
            let dur_ns = u64::try_from(u128::from(samples) * ns_per_sec / rate).unwrap_or(0);
            let writable = buffer.make_mut();
            writable.set_pts(gst::ClockTime::from_nseconds(pts_ns));
            writable.set_dts(gst::ClockTime::NONE);
            writable.set_duration(gst::ClockTime::from_nseconds(dur_ns));
            writable.unset_flags(gst::BufferFlags::DISCONT);
        }
        gst::PadProbeReturn::Ok
    });
    frames
}
