//! A counting player and a recording call for the local playback proofs: a WAV whose every
//! frame carries its own number, a player pipeline that plays it (with a video stream beside it)
//! into the sink a call hands out, and a call whose speaker records which frames it played, and
//! when.

use gst::prelude::*;
use gstreamer as gst;
use papo_call::{GstreamerMediaFactory, LocalPlayback, MediaDevices, ReceiveSlots};
use papo_sdk::{
    CallAttemptId, InitialMediaSettings, MediaEngineFactory, MediaLease, MediaReportKind,
    MediaReportSink,
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc;

pub(crate) const RATE: u64 = 48_000;

/// Whether `webrtcdsp` is here to test. It is optional, and Ubuntu 24.04's plugins-bad lacks it:
/// a test that needs it then says it was not run.
pub(crate) fn webrtcdsp_here() -> bool {
    papo_call::init_gstreamer().unwrap();
    let here = papo_call::audio_processing_available();
    if !here {
        eprintln!("not run: webrtcdsp is not installed");
    }
    here
}

pub(crate) fn now() -> gst::ClockTime {
    gst::SystemClock::obtain().time()
}

/// A frame of the counting file: its number in two 14-bit halves, each one higher so that no
/// frame is silence.
pub(crate) fn frame(number: u64) -> [i16; 2] {
    let half = |bits: u64| i16::try_from((bits & 0x3fff) + 1).unwrap();
    [half(number), half(number >> 14)]
}

pub(crate) fn number(frame: [i16; 2]) -> Option<u64> {
    let [low, high] = frame.map(|half| u64::try_from(half).ok()?.checked_sub(1));
    Some(low? | (high? << 14))
}

/// A 48 kHz stereo WAV of `seconds` whose frames count up from zero.
pub(crate) fn counting_wav(seconds: u64) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let frames = seconds * RATE;
    let bytes = u32::try_from(frames * 4).unwrap();
    let mut wav = Vec::with_capacity(44 + bytes as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(48_000u32.to_le_bytes());
    wav.extend((48_000u32 * 4).to_le_bytes());
    wav.extend(4u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    for n in 0..frames {
        for half in frame(n) {
            wav.extend(half.to_le_bytes());
        }
    }
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "papo-local-playback-{}-{}.wav",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, wav).unwrap();
    path
}

/// What the call's speaker played: each buffer's first frame number with the moment it played,
/// and every counting frame in order.
#[derive(Default)]
pub(crate) struct Heard {
    pub(crate) starts: Vec<(gst::ClockTime, u64)>,
    pub(crate) frames: Vec<u64>,
    played: gst::ClockTime,
}

/// A silent microphone, counted, and a speaker that records what it plays.
#[derive(Default)]
pub(crate) struct Host {
    heard: Arc<Mutex<Heard>>,
    pub(crate) microphones: AtomicUsize,
}

impl MediaDevices for Host {
    fn microphone(&self) -> Option<gst::Element> {
        self.microphones.fetch_add(1, Ordering::Relaxed);
        gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property_from_str("wave", "silence")
            .build()
            .ok()
    }

    fn speaker(&self) -> Option<gst::Element> {
        let sink = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .property("signal-handoffs", true)
            .build()
            .ok()?;
        let heard = Arc::clone(&self.heard);
        sink.connect("handoff", false, move |args| {
            let at = now();
            let buffer = args[1].get::<gst::Buffer>().ok()?;
            let map = buffer.map_readable().ok()?;
            let mut heard = heard.lock().unwrap();
            heard.played += buffer.duration().unwrap_or_default();
            let mut first = None;
            for [l0, l1, r0, r1] in map.as_chunks::<4>().0 {
                let left = i16::from_le_bytes([*l0, *l1]);
                let right = i16::from_le_bytes([*r0, *r1]);
                if let Some(n) = number([left, right]) {
                    first.get_or_insert(n);
                    heard.frames.push(n);
                }
            }
            if let Some(n) = first {
                heard.starts.push((at, n));
            }
            None
        });
        Some(sink)
    }
}

impl Host {
    pub(crate) fn heard(&self) -> std::sync::MutexGuard<'_, Heard> {
        self.heard.lock().unwrap()
    }

    /// Every counting frame the speaker played so far, in order.
    pub(crate) fn frames(&self) -> Vec<u64> {
        self.heard().frames.clone()
    }

    /// How much sound the speaker plays over `span`.
    pub(crate) async fn played_over(&self, span: Duration) -> Duration {
        let before = self.heard().played;
        tokio::time::sleep(span).await;
        Duration::from_nanos((self.heard().played - before).nseconds())
    }
}

pub(crate) struct Call {
    pub(crate) lease: Box<dyn MediaLease>,
    reports: mpsc::Receiver<papo_sdk::MediaReport>,
}

pub(crate) async fn call(
    host: &Arc<Host>,
    local: &LocalPlayback,
    settings: InitialMediaSettings,
) -> Call {
    let factory = GstreamerMediaFactory::new(host.clone(), ReceiveSlots::default())
        .with_local_playback(local.clone());
    let (sink, reports) = MediaReportSink::channel(64);
    let lease = factory
        .start(CallAttemptId::from_raw(1), vec![], settings, sink)
        .await
        .unwrap();
    // Offered once the call plays and its latency is known.
    for _ in 0..200 {
        if local.route().through_call() {
            return Call { lease, reports };
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the call was never offered to players");
}

impl Call {
    pub(crate) async fn end(mut self) {
        self.lease.stop();
        while let Some(report) = self.reports.recv().await {
            if matches!(report.kind, MediaReportKind::Drained) {
                return;
            }
        }
    }
}

/// A player of the counting file into the call, with a video stream beside it whose frames
/// record when they show.
pub(crate) struct Player {
    pub(crate) pipeline: gst::Pipeline,
    pub(crate) volume: gst::Element,
    /// Each video frame shown: when, and its place in the media.
    pub(crate) shown: Arc<Mutex<Vec<(gst::ClockTime, gst::ClockTime)>>>,
    _file: TempFile,
}

pub(crate) struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Player {
    pub(crate) fn new(local: &LocalPlayback) -> Self {
        let file = TempFile(counting_wav(4));
        let pipeline = gst::parse::launch(&format!(
            "filesrc location={} ! wavparse name=parse ! audioconvert ! audioresample ! volume name=volume \
             videotestsrc ! video/x-raw,framerate=50/1,width=16,height=16 \
             ! fakesink name=frames sync=true signal-handoffs=true",
            file.0.display()
        ))
        .unwrap()
        .downcast::<gst::Pipeline>()
        .unwrap();
        // As the call's: no device's clock, which goes when the device does.
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));
        let (route, sink) = local
            .call_sink()
            .expect("the call takes the player's sound");
        assert!(route.through_call());
        pipeline.add(&sink).unwrap();
        let volume = pipeline.by_name("volume").unwrap();
        volume.link(&sink).unwrap();
        let shown = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&shown);
        pipeline
            .by_name("frames")
            .unwrap()
            .connect("handoff", false, move |args| {
                let buffer = args[1].get::<gst::Buffer>().ok()?;
                record.lock().unwrap().push((now(), buffer.pts()?));
                None
            });
        Self {
            pipeline,
            volume,
            shown,
            _file: file,
        }
    }

    pub(crate) fn set(&self, state: gst::State) {
        self.pipeline.set_state(state).unwrap();
        let _ = self.pipeline.state(gst::ClockTime::from_seconds(5));
    }

    /// Holds the sound's thread for `pause` at its first buffer from `at` on in the media.
    pub(crate) fn stall_sound_once(&self, at: gst::ClockTime, pause: Duration) {
        let stalled = std::sync::atomic::AtomicBool::new(false);
        let parse = self.pipeline.by_name("parse").unwrap();
        parse
            .static_pad("src")
            .unwrap()
            .add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                let reached = info
                    .buffer()
                    .and_then(|buffer| buffer.pts())
                    .is_some_and(|pts| pts >= at);
                if reached && !stalled.swap(true, Ordering::Relaxed) {
                    std::thread::sleep(pause);
                }
                gst::PadProbeReturn::Ok
            });
    }

    pub(crate) fn seek(&self, to: gst::ClockTime) {
        self.pipeline
            .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, to)
            .unwrap();
        let _ = self.pipeline.state(gst::ClockTime::from_seconds(5));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Where the counting frames jump: each frame that doesn't follow the one before it.
pub(crate) fn jumps(frames: &[u64]) -> Vec<(u64, u64)> {
    frames
        .windows(2)
        .filter(|pair| pair[1] != pair[0] + 1)
        .map(|pair| (pair[0], pair[1]))
        .collect()
}

/// How far apart `player`'s sound and frames played, in milliseconds, from `since` on: the
/// median of how late each played (the moment it played less its place in the media), sound
/// against frames.
pub(crate) fn apart_ms(host: &Host, player: &Player, since: gst::ClockTime) -> i64 {
    let lag = |at: gst::ClockTime, place: gst::ClockTime| {
        i64::try_from(at.nseconds()).unwrap() - i64::try_from(place.nseconds()).unwrap()
    };
    let median = |mut lags: Vec<i64>| {
        lags.sort_unstable();
        lags[lags.len() / 2]
    };
    let frames = median(
        player
            .shown
            .lock()
            .unwrap()
            .iter()
            .filter(|(at, _)| *at >= since)
            .map(|(at, pts)| lag(*at, *pts))
            .collect(),
    );
    let sound = median(
        host.heard()
            .starts
            .iter()
            .filter(|(at, _)| *at >= since)
            .map(|(at, n)| lag(*at, gst::ClockTime::from_nseconds(n * 1_000_000_000 / RATE)))
            .collect(),
    );
    (sound - frames).abs() / 1_000_000
}
