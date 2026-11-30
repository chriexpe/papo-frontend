//! Play a test sound: Papo's test sound (Christian's recording, `assets/test-sound.mp3`, 4.6 s)
//! played once at the output volume, on a thread of its own. Through the open call that takes
//! Papo's sound (so the call's echo canceller hears it, `local_playback.rs`), else on the chosen
//! speaker. Where it plays is chosen when it starts and never moves: if the call refuses it, it
//! stops; if the call ends, the rest of it goes unheard.
//!
//! MP3 needs `mpegaudioparse` and `mpg123audiodec` (GStreamer's good plugins), which calls don't
//! use: without them the sound is unavailable, and calls are untouched.

use crate::{
    call_sink_refused, device_route::DeviceRoute, mic::gain, pipeline::element,
    test_session::DeviceTests,
};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as gst_app;
use papo_sdk::AudioDeviceKind;
use std::{sync::mpsc, time::Duration};

/// The test sound, as recorded.
const SOUND: &[u8] = include_bytes!("../assets/test-sound.mp3");

/// How often the sound's thread looks for a stop between bus messages.
const STOP_POLL: Duration = Duration::from_millis(100);

/// The test sound can't play here: an element is missing, or there is no speaker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TestSoundUnavailable;

/// The test sound while it plays. Dropping it stops the sound, on its own thread: dropping
/// never waits.
pub struct TestSound {
    _stop: mpsc::Sender<()>,
}

impl TestSound {
    pub(crate) fn play(
        session: &DeviceTests,
        output_volume_percent: u16,
        finished: Box<dyn FnOnce() + Send>,
    ) -> Result<Self, TestSoundUnavailable> {
        let graph = build(session, output_volume_percent).map_err(|()| TestSoundUnavailable)?;
        graph
            .set_state(gst::State::Playing)
            .map_err(|_| TestSoundUnavailable)?;
        let (stop, stopped) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("papo-test-sound".into())
            .spawn(move || {
                wait_for_end(&graph, &stopped);
                let _ = graph.set_state(gst::State::Null);
                finished();
            });
        spawned.map_err(|_| TestSoundUnavailable)?;
        Ok(Self { _stop: stop })
    }
}

/// The sound's graph, decoding into the call's sink or the chosen speaker at `volume_percent`.
fn build(session: &DeviceTests, volume_percent: u16) -> Result<gst::Pipeline, ()> {
    let graph = gst::Pipeline::new();
    // As the call's, which its sink needs; and no device's clock, which goes with the device.
    graph.use_clock(Some(&gst::SystemClock::obtain()));
    let source = gst_app::AppSrc::builder()
        .caps(
            &gst::Caps::builder("audio/mpeg")
                .field("mpegversion", 1i32)
                .build(),
        )
        .format(gst::Format::Bytes)
        .build();
    let volume = element("volume").map_err(|_| ())?;
    volume.set_property("volume", gain(volume_percent));
    let sink = match session.local_playback.call_sink() {
        Some((_, through_call)) => through_call,
        None => DeviceRoute::new(AudioDeviceKind::Speaker)
            .open(session.devices.as_ref(), Ok)
            .ok_or(())?,
    };
    let chain = [
        source.clone().upcast(),
        element("mpegaudioparse").map_err(|_| ())?,
        element("mpg123audiodec").map_err(|_| ())?,
        element("audioconvert").map_err(|_| ())?,
        element("audioresample").map_err(|_| ())?,
        volume,
        sink,
    ];
    graph.add_many(&chain).map_err(|_| ())?;
    gst::Element::link_many(&chain).map_err(|_| ())?;
    source
        .push_buffer(gst::Buffer::from_slice(SOUND))
        .map_err(|_| ())?;
    source.end_of_stream().map_err(|_| ())?;
    Ok(graph)
}

/// Waits until the sound ends, fails, is refused by the call, or is stopped.
fn wait_for_end(graph: &gst::Pipeline, stopped: &mpsc::Receiver<()>) {
    let Some(bus) = graph.bus() else {
        return;
    };
    while let Err(mpsc::TryRecvError::Empty) = stopped.try_recv() {
        let Some(message) = bus.timed_pop(gst::ClockTime::from_nseconds(
            u64::try_from(STOP_POLL.as_nanos()).unwrap_or(u64::MAX),
        )) else {
            continue;
        };
        let ended = matches!(
            message.view(),
            gst::MessageView::Eos(_) | gst::MessageView::Error(_)
        ) || call_sink_refused(&message);
        if ended {
            return;
        }
    }
}
