//! Test microphone: the level of what the microphone sends, for the settings' meter, read on a
//! thread of the test's own every 50 ms. The microphone opens only while a test runs and closes
//! when it is dropped (Christian, 2026-11-29: never on its own when the page opens).
//!
//! The level is what a call would send (Christian, 2026-11-30): after noise suppression and the
//! input volume, as the call line's RFC 6464 level (`send_level.rs`), so the sensitivity mark
//! means "sound under it isn't sent". While a call's microphone is open, the meter shows that
//! call's own level and the test opens nothing (Christian, 2026-11-30). Otherwise (no call, or
//! a call that is muted), the test opens the chosen microphone in a graph of its own, never the
//! call's. Echo cancellation has nothing to cancel there, so only noise suppression runs.
//!
//! When the call is about to open its microphone, the test's own capture lets go first (the
//! engine waits for it): some devices can't be open twice. The device is picked when the test's
//! capture opens; a device change, or a change of noise suppression, is followed by starting the
//! test again. A device that can't be opened, or a capture that fails, isn't retried: the meter
//! then reads nothing, as it does for a level that stopped coming (`send_level.rs`).

use crate::{
    audio_processing::Processing,
    capture::Capture,
    device_route::DeviceRoute,
    mic::{gain, pcm_caps},
    pipeline::{Branch, element, filter, pad},
    send_level::{SendLevel, level_writer},
    test_session::DeviceTests,
};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::{AudioDeviceKind, AudioProcessing};
use std::{
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant},
};

/// How often the meter hears the level.
const METER_PERIOD: Duration = Duration::from_millis(50);

/// What a test measures with, as the person set it for calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MicrophoneTestSettings {
    /// The input volume, 0–200 %.
    pub input_volume_percent: u16,
    /// Noise suppression applies; echo cancellation is left out of a test of its own.
    pub processing: AudioProcessing,
}

/// A running Test microphone. Dropping it stops the test and lets the microphone go, on the
/// test's thread: dropping never waits.
pub struct MicrophoneTest {
    commands: mpsc::Sender<Command>,
}

enum Command {
    InputVolume(u16),
}

impl MicrophoneTest {
    pub(crate) fn start(
        session: DeviceTests,
        settings: MicrophoneTestSettings,
        level_dbov: Box<dyn Fn(Option<i8>) + Send>,
    ) -> Self {
        let (commands, inbox) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("papo-mic-test".into())
            .spawn(move || run(&session, settings, level_dbov.as_ref(), &inbox));
        if spawned.is_err() {
            log::warn!("Test microphone couldn't start its thread");
        }
        Self { commands }
    }

    /// The input volume moved: the test's own capture follows it at once. A call's level
    /// follows the call's input volume, which the call is told about.
    pub fn set_input_volume(&self, percent: u16) {
        let _ = self.commands.send(Command::InputVolume(percent));
    }
}

/// What the meter reads from.
enum Source {
    /// Nothing: the test's own microphone couldn't open.
    Nothing,
    /// A voice recording holds the microphone, or is still letting it go: the test opens its
    /// own as soon as it is free, tried again at each reading.
    Waiting,
    /// The call's line, by its registration.
    Call {
        id: u64,
        level: SendLevel,
    },
    // Boxed: a whole capture beside a pad and a number.
    Own(Box<OwnCapture>),
}

impl Source {
    fn dbov(&mut self) -> Option<i8> {
        match self {
            Self::Nothing | Self::Waiting => None,
            Self::Call { level, .. } => level.dbov(),
            Self::Own(capture) => capture.level.dbov(),
        }
    }
}

fn run(
    session: &DeviceTests,
    mut settings: MicrophoneTestSettings,
    level_dbov: &(dyn Fn(Option<i8>) + Send),
    inbox: &mpsc::Receiver<Command>,
) {
    let mut source = follow(None, session, &settings);
    let mut next_reading = Instant::now() + METER_PERIOD;
    loop {
        let wait = next_reading.saturating_duration_since(Instant::now());
        match inbox.recv_timeout(wait) {
            Ok(Command::InputVolume(percent)) => {
                settings.input_volume_percent = percent;
                if let Source::Own(capture) = &source {
                    capture.input_volume.set_property("volume", gain(percent));
                }
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            // The test was dropped.
            Err(RecvTimeoutError::Disconnected) => break,
        }
        next_reading += METER_PERIOD;
        source = follow(Some(source), session, &settings);
        level_dbov(source.dbov());
    }
}

/// The source the meter should read now, keeping `current` when it still is: the call's line
/// while its microphone is open, else the test's own capture, opened once.
fn follow(
    current: Option<Source>,
    session: &DeviceTests,
    settings: &MicrophoneTestSettings,
) -> Source {
    match (session.calls.open_line(), current) {
        (Some(line), Some(Source::Call { id, level })) if id == line.id => {
            Source::Call { id, level }
        }
        // The call's microphone is open: the test's own lets go of the device as it is dropped.
        (Some(line), _) => Source::Call {
            id: line.id,
            level: SendLevel::watch(&line.level_out),
        },
        // A capture that failed lets the device go and isn't tried again.
        (None, Some(Source::Own(capture))) if capture.failed() => Source::Nothing,
        (None, Some(own @ (Source::Own(_) | Source::Nothing))) => own,
        // Claimed as a recording claims it, so the two never hold the device at once.
        (None, _) => match session.calls.claim_microphone() {
            Some(held) => OwnCapture::open(session, settings, held)
                .map_or(Source::Nothing, |capture| Source::Own(Box::new(capture))),
            None => Source::Waiting,
        },
    }
}

/// The test's own microphone, in a graph of its own, shaped as the call's line up to its level.
struct OwnCapture {
    graph: gst::Pipeline,
    input_volume: gst::Element,
    level: SendLevel,
    // Dropped before the line it feeds.
    _capture: Capture,
    _line: Branch,
    // Last: counted until the device has stopped.
    _held: tokio::sync::OwnedSemaphorePermit,
}

impl OwnCapture {
    fn open(
        session: &DeviceTests,
        settings: &MicrophoneTestSettings,
        held: tokio::sync::OwnedSemaphorePermit,
    ) -> Option<Self> {
        let graph = gst::Pipeline::new();
        let format = filter(&pcm_caps()).ok()?;
        let line_in = pad(&format, "sink").ok()?;
        let input_volume = element("volume").ok()?;
        input_volume.set_property("volume", gain(settings.input_volume_percent));
        let level_out = level_writer().ok()?;
        let level = SendLevel::watch(&pad(&level_out, "src").ok()?);
        let sink = element("fakesink").ok()?;
        sink.set_property("sync", false);
        sink.set_property("async", false);
        // No `audiomixer` here: Test microphone has a single input and no permanent RTP line.
        // A single-input `audiomixer` with `ignore-inactive-pads=true` hits EOS on startup when
        // a live PipeWire source takes >10 ms for its first quantum, and emits synthetic GAP
        // silence buffers when live quanta arrive later than its 10 ms output period.
        let line = Branch::attach(
            &graph,
            vec![format, input_volume.clone(), level_out, sink],
            None,
            None,
        )
        .ok()?;
        let processing = Processing::without_call(settings.processing);
        let mut processor_failed = false;
        let capture = DeviceRoute::new(AudioDeviceKind::Microphone).open(
            session.devices.as_ref(),
            |source| {
                Capture::open_into_pad(&graph, &line_in, source, &processing, &mut processor_failed)
            },
        )?;
        graph.set_state(gst::State::Playing).ok()?;
        Some(Self {
            graph,
            input_volume,
            level,
            _capture: capture,
            _line: line,
            _held: held,
        })
    }

    /// Whether the capture's graph failed (a device gone, a processor that stopped). Reads
    /// every message waiting, so none piles up over a long test.
    fn failed(&self) -> bool {
        let Some(bus) = self.graph.bus() else {
            return false;
        };
        let mut failed = false;
        while let Some(message) = bus.pop() {
            failed |= matches!(message.view(), gst::MessageView::Error(_));
        }
        failed
    }
}

impl Drop for OwnCapture {
    fn drop(&mut self) {
        let _ = self.graph.set_state(gst::State::Null);
    }
}
