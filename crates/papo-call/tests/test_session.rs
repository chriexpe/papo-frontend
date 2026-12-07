//! The device test session against synthetic devices: a live tone stands for each microphone
//! opened (each remembered, to count what is open and where), and a recording sink for the
//! speaker. Calls run unnegotiated; unmuting one opens its microphone, as in `processing.rs`.

use gst::prelude::*;
use gstreamer as gst;
use papo_call::{GstreamerMediaFactory, MediaDevices, MicrophoneTestSettings, ReceiveSlots};
use papo_sdk::{
    AudioProcessing, CallAttemptId, CaptureState, InitialMediaSettings, MediaCommand,
    MediaEngineFactory, MediaLease, MediaReportKind, MediaReportSink,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

/// Microphones that are tones at half scale, and a speaker that keeps the loudest sample it
/// played. An exclusive host's microphone can't be open twice, as some devices can't.
#[derive(Default)]
struct Host {
    exclusive: bool,
    microphones: Mutex<Vec<gst::glib::WeakRef<gst::Element>>>,
    speakers: Mutex<Vec<gst::glib::WeakRef<gst::Element>>>,
    loudest: Arc<Mutex<i16>>,
}

impl Host {
    /// The microphones still open, with the graph each sits in.
    fn open_microphones(&self) -> Vec<Option<gst::Object>> {
        let microphones = self.microphones.lock().unwrap();
        microphones
            .iter()
            .filter_map(gst::glib::WeakRef::upgrade)
            .filter(|mic| mic.current_state() != gst::State::Null)
            .map(|mic| mic.parent())
            .collect()
    }

    /// The graph the call's speaker sits in.
    fn call_graph(&self) -> Option<gst::Object> {
        let speakers = self.speakers.lock().unwrap();
        speakers
            .iter()
            .filter_map(gst::glib::WeakRef::upgrade)
            .find_map(|speaker| speaker.parent())
    }

    fn loudest(&self) -> i16 {
        *self.loudest.lock().unwrap()
    }
}

impl MediaDevices for Host {
    fn microphone(&self) -> Option<gst::Element> {
        if self.exclusive && !self.open_microphones().is_empty() {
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
        // Recorded as 16-bit samples, whatever the sound arrives as.
        let convert = gst::ElementFactory::make("audioconvert").build().ok()?;
        let format = gst::ElementFactory::make("capsfilter")
            .property(
                "caps",
                gst::Caps::builder("audio/x-raw")
                    .field("format", "S16LE")
                    .build(),
            )
            .build()
            .ok()?;
        let sink = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .property("signal-handoffs", true)
            .build()
            .ok()?;
        let loudest = Arc::clone(&self.loudest);
        sink.connect("handoff", false, move |args| {
            let buffer = args[1].get::<gst::Buffer>().ok()?;
            let map = buffer.map_readable().ok()?;
            let peak = map
                .as_chunks::<2>()
                .0
                .iter()
                .map(|bytes| i16::from_le_bytes(*bytes).saturating_abs())
                .max()
                .unwrap_or(0);
            let mut loudest = loudest.lock().unwrap();
            *loudest = (*loudest).max(peak);
            None
        });
        let bin = gst::Bin::new();
        bin.add_many([&convert, &format, &sink]).ok()?;
        gst::Element::link_many([&convert, &format, &sink]).ok()?;
        let inlet = convert.static_pad("sink")?;
        bin.add_pad(&gst::GhostPad::with_target(&inlet).ok()?)
            .ok()?;
        let bin = bin.upcast::<gst::Element>();
        self.speakers.lock().unwrap().push(bin.downgrade());
        Some(bin)
    }
}

const SETTINGS: MicrophoneTestSettings = MicrophoneTestSettings {
    input_volume_percent: 100,
    processing: AudioProcessing::OFF,
};

/// The level a meter heard last, in dBov.
type Heard = Arc<Mutex<Option<i8>>>;

/// The level the meter heard last, kept from its callback.
fn meter() -> (Heard, impl Fn(Option<i8>) + Send + 'static) {
    let heard = Arc::new(Mutex::new(None));
    let kept = Arc::clone(&heard);
    (heard, move |level| *kept.lock().unwrap() = level)
}

/// Waits up to 2 s for `condition`.
async fn eventually(mut condition: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        if condition() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    condition()
}

struct Call {
    lease: Box<dyn MediaLease>,
    reports: mpsc::Receiver<papo_sdk::MediaReport>,
}

async fn call(factory: &GstreamerMediaFactory) -> Call {
    let (sink, reports) = MediaReportSink::channel(64);
    let lease = factory
        .start(
            CallAttemptId::from_raw(1),
            vec![],
            InitialMediaSettings::default(),
            sink,
        )
        .await
        .unwrap();
    Call { lease, reports }
}

impl Call {
    async fn end(mut self) {
        self.lease.stop();
        while let Some(report) = self.reports.recv().await {
            if matches!(report.kind, MediaReportKind::Drained) {
                return;
            }
        }
    }
}

fn factory(host: &Arc<Host>) -> GstreamerMediaFactory {
    papo_call::init_gstreamer().unwrap();
    GstreamerMediaFactory::new(host.clone(), ReceiveSlots::default())
}

#[tokio::test]
async fn outside_a_call_the_test_opens_the_microphone_reads_it_and_lets_it_go() {
    let host = Arc::new(Host::default());
    let tests = factory(&host).device_tests();
    let (heard, level) = meter();
    let test = tests.test_microphone(SETTINGS, level);
    assert!(eventually(|| heard.lock().unwrap().is_some()).await);
    assert_eq!(host.open_microphones().len(), 1);
    let full = heard.lock().unwrap().unwrap();
    assert!(
        (-10..=-7).contains(&full),
        "a tone at half scale read {full} dBov"
    );

    // Half the input volume: 6 dB less is sent.
    test.set_input_volume(50);
    assert!(
        eventually(|| heard.lock().unwrap().is_some_and(|half| full - half >= 5)).await,
        "{:?} after halving",
        heard.lock().unwrap()
    );
    drop(test);
    assert!(eventually(|| host.open_microphones().is_empty()).await);
}

/// The call's level itself flows only once the call's line is negotiated: the call-sfu proof
/// reads it. Here, the test opens nothing beside the call's microphone.
#[tokio::test]
async fn while_a_call_s_microphone_is_open_the_test_opens_nothing() {
    let host = Arc::new(Host::default());
    let factory = factory(&host);
    let call = call(&factory).await;
    call.lease
        .send(MediaCommand::SetMuted { muted: false })
        .unwrap();
    assert!(eventually(|| host.open_microphones().len() == 1).await);
    let (_, level) = meter();
    let test = factory.device_tests().test_microphone(SETTINGS, level);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(host.open_microphones().len(), 1, "only the call's");
    drop(test);
    call.end().await;
}

#[tokio::test]
async fn in_a_muted_call_the_test_opens_its_own_and_gives_way_when_the_call_unmutes() {
    let host = Arc::new(Host {
        exclusive: true,
        ..Host::default()
    });
    let factory = factory(&host);
    let mut call = call(&factory).await;
    let (heard, level) = meter();
    let test = factory.device_tests().test_microphone(SETTINGS, level);
    assert!(eventually(|| heard.lock().unwrap().is_some()).await);
    let open = host.open_microphones();
    assert_eq!(open.len(), 1);
    assert!(host.call_graph().is_some());
    assert_ne!(open[0], host.call_graph(), "never in the call's graph");

    call.lease
        .send(MediaCommand::SetMuted { muted: false })
        .unwrap();
    // The test's own lets go first, so the call opens the device that can't be open twice.
    assert!(
        eventually(|| {
            let open = host.open_microphones();
            open.len() == 1 && open[0] == host.call_graph()
        })
        .await
    );
    let mut opened = false;
    while let Ok(report) = call.reports.try_recv() {
        match report.kind {
            MediaReportKind::MicCapture(CaptureState::Active) => opened = true,
            MediaReportKind::MicCapture(CaptureState::Unavailable) => {
                panic!("the call lost its microphone to the test")
            }
            _ => {}
        }
    }
    assert!(opened, "the call's microphone opened");
    drop(test);
    call.end().await;
}

#[tokio::test]
async fn when_the_call_ends_the_test_takes_the_microphone_back() {
    let host = Arc::new(Host {
        exclusive: true,
        ..Host::default()
    });
    let factory = factory(&host);
    let call = call(&factory).await;
    call.lease
        .send(MediaCommand::SetMuted { muted: false })
        .unwrap();
    assert!(eventually(|| host.open_microphones().len() == 1).await);
    let (heard, level) = meter();
    let _test = factory.device_tests().test_microphone(SETTINGS, level);
    let call_graph = host.call_graph().expect("call speaker has a graph");
    assert_eq!(host.open_microphones(), [Some(call_graph.clone())]);
    call.end().await;
    assert!(
        eventually(|| {
            let open = host.open_microphones();
            matches!(open.as_slice(), [Some(graph)] if *graph != call_graph)
        })
        .await
    );
    // Require a fresh sample from the settings microphone after the handoff.
    *heard.lock().unwrap() = None;
    assert!(eventually(|| heard.lock().unwrap().is_some_and(|level| level > -20)).await);
}

/// Whether this GStreamer decodes the test sound; a test that needs it says when not.
fn mp3_here() -> bool {
    papo_call::init_gstreamer().unwrap();
    let here = ["mpegaudioparse", "mpg123audiodec"]
        .iter()
        .all(|name| gst::ElementFactory::find(name).is_some());
    if !here {
        eprintln!("not run: no MP3 decoder");
    }
    here
}

#[tokio::test]
async fn the_test_sound_plays_on_the_speaker_at_the_output_volume() {
    if !mp3_here() {
        return;
    }
    let play = |percent| {
        let host = Arc::new(Host::default());
        let ended = Arc::new(AtomicBool::new(false));
        let ends = Arc::clone(&ended);
        let sound = factory(&host)
            .device_tests()
            .play_test_sound(percent, move || ends.store(true, Ordering::Relaxed))
            .unwrap();
        (host, ended, sound)
    };
    // Stopped partway: it never says it finished.
    let (host, ended, sound) = play(100);
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let full = f64::from(host.loudest());
    drop(sound);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!ended.load(Ordering::Relaxed), "stopped, not finished");
    // Played out (4.6 s): it does.
    let (host, ended, _sound) = play(50);
    let until = Instant::now() + Duration::from_secs(8);
    while !ended.load(Ordering::Relaxed) && Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(ended.load(Ordering::Relaxed), "finished once played out");
    let half = f64::from(host.loudest());
    assert!(full > 1_000.0, "loudest {full}");
    assert!((half / full - 0.5).abs() < 0.05, "{half} at 50 % of {full}");
}

#[tokio::test]
async fn during_a_call_the_test_sound_plays_through_it() {
    if !mp3_here() {
        return;
    }
    if !papo_call::audio_processing_available() {
        eprintln!("not run: webrtcdsp is not installed");
        return;
    }
    let host = Arc::new(Host::default());
    let local = papo_call::LocalPlayback::new();
    let factory = factory(&host).with_local_playback(local.clone());
    let call = call(&factory).await;
    assert!(eventually(|| local.route().through_call()).await);
    let sound = factory.device_tests().play_test_sound(100, || {}).unwrap();
    assert!(
        eventually(|| host.loudest() > 1_000).await,
        "heard in the call"
    );
    assert_eq!(
        host.speakers.lock().unwrap().len(),
        1,
        "no speaker of its own"
    );
    drop(sound);
    call.end().await;
}

/// A live source whose first 1024-sample quantum arrives after 25 ms (matching a PipeWire mic
/// starting up), which previously triggered EOS on a single-input `audiomixer`.
struct DelayedLiveMic;

impl MediaDevices for DelayedLiveMic {
    fn microphone(&self) -> Option<gst::Element> {
        let src = gstreamer_app::AppSrc::builder()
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
        let mut pcm = Vec::with_capacity(1024 * 4);
        for i in 0..1024u32 {
            let sample = (12_000.0
                * (2.0 * std::f64::consts::PI * 440.0 * f64::from(i) / 48_000.0).sin())
                as i16;
            pcm.extend_from_slice(&sample.to_le_bytes());
            pcm.extend_from_slice(&sample.to_le_bytes());
        }
        let writer = src.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(25));
            for _ in 0..40 {
                let mut buffer = gst::Buffer::from_slice(pcm.clone());
                if let Some(b) = buffer.get_mut() {
                    b.set_duration(gst::ClockTime::from_nseconds(1024 * 1_000_000_000 / 48_000));
                }
                if writer.push_buffer(buffer).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(21));
            }
        });
        Some(src.upcast())
    }
}

#[tokio::test]
async fn microphone_test_does_not_stall_or_blink_when_live_capture_starts_after_first_quantum() {
    papo_call::init_gstreamer().unwrap();
    let factory = GstreamerMediaFactory::new(Arc::new(DelayedLiveMic), ReceiveSlots::default());
    let readings = Arc::new(Mutex::new(Vec::<Option<i8>>::new()));
    let kept = Arc::clone(&readings);
    let test = factory.device_tests().test_microphone(
        MicrophoneTestSettings {
            input_volume_percent: 100,
            // The level this test's floor was measured at.
            processing: AudioProcessing {
                echo_cancellation: false,
                noise_suppression: papo_call::audio_processing_available(),
                noise_suppression_level: papo_sdk::NoiseSuppressionLevel::Moderate,
            },
        },
        move |level| kept.lock().unwrap().push(level),
    );
    tokio::time::sleep(Duration::from_millis(700)).await;
    drop(test);
    let seen = readings.lock().unwrap().clone();
    let active: Vec<i8> = seen
        .iter()
        .skip_while(|r| r.is_none())
        .filter_map(|r| *r)
        .collect();
    assert!(
        active.len() >= 8,
        "expected steady readings from delayed live capture, got {seen:?}"
    );
    assert!(
        active.iter().all(|&db| db > -40),
        "steady tone must not blink to silence: {active:?}"
    );
}
