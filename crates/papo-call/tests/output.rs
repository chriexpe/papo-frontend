//! The call's output keeps playing all its sound, without devices. In a call the sound reaches
//! the speaker's queue soon after its timestamp but plays a latency later, 270 ms once the
//! jitter buffer and decoder count; a speaker that plays that much late stands for it here.

use gst::prelude::*;
use gstreamer as gst;
use papo_call::{AudioDeviceId, DeviceChoice, GstreamerMediaFactory, MediaDevices, ReceiveSlots};
use papo_sdk::{
    AudioDeviceKind, CallAttemptId, InitialMediaSettings, MediaCommand, MediaEngineFactory,
    MediaReportSink,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// How much later than here sound plays in a call (measured).
const CALL_LATENCY_NS: i64 = 270_000_000;

/// Speakers that count how much sound they played; the second one is chosen on request.
#[derive(Default)]
struct Host {
    played_ns: Arc<AtomicU64>,
    second_chosen: Mutex<bool>,
}

impl Host {
    fn speaker_named(&self) -> Option<gst::Element> {
        let sink = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .property("ts-offset", CALL_LATENCY_NS)
            .property("signal-handoffs", true)
            .build()
            .ok()?;
        let played = Arc::clone(&self.played_ns);
        sink.connect("handoff", false, move |args| {
            if let Ok(buffer) = args[1].get::<gst::Buffer>() {
                let duration = buffer.duration().map_or(0, gst::ClockTime::nseconds);
                played.fetch_add(duration, Ordering::Relaxed);
            }
            None
        });
        Some(sink)
    }

    /// How much sound the speakers play over `span`.
    async fn played_over(&self, span: Duration) -> Duration {
        let before = self.played_ns.load(Ordering::Relaxed);
        tokio::time::sleep(span).await;
        Duration::from_nanos(self.played_ns.load(Ordering::Relaxed) - before)
    }
}

impl MediaDevices for Host {
    fn speaker(&self) -> Option<gst::Element> {
        self.speaker_named()
    }

    fn chosen(&self, kind: AudioDeviceKind) -> DeviceChoice {
        if kind == AudioDeviceKind::Speaker && *self.second_chosen.lock().unwrap() {
            return DeviceChoice::Listed {
                id: AudioDeviceId::from_stored("second".into()),
                listing: 1,
                selection: 1,
            };
        }
        DeviceChoice::SystemDefault
    }

    fn open_chosen(&self, _kind: AudioDeviceKind, _id: &AudioDeviceId) -> Option<gst::Element> {
        self.speaker_named()
    }
}

#[tokio::test]
async fn the_output_plays_all_its_sound_before_and_after_a_speaker_switch() {
    papo_call::init_gstreamer().unwrap();
    let host = Arc::new(Host::default());
    let factory = GstreamerMediaFactory::new(host.clone(), ReceiveSlots::default());
    let (sink, mut reports) = MediaReportSink::channel(64);
    let lease = factory
        .start(
            CallAttemptId::from_raw(1),
            vec![],
            InitialMediaSettings::default(),
            sink,
        )
        .await
        .unwrap();
    // Settled: the first sound waits out the latency.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let span = Duration::from_secs(1);
    let played = host.played_over(span).await;
    assert!(played > span * 9 / 10, "played {played:?} of {span:?}");

    *host.second_chosen.lock().unwrap() = true;
    lease.send(MediaCommand::DevicesChanged).unwrap();
    let switched = Instant::now();
    while reports.try_recv().is_err() && switched.elapsed() < Duration::from_secs(2) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let played = host.played_over(span).await;
    assert!(
        played > span * 9 / 10,
        "after the switch, played {played:?} of {span:?}"
    );
    lease.stop();
}
