//! Echo cancellation and noise suppression through a running lease, without devices: what each
//! microphone capture is built with, and what a change of setting rebuilds. These calls never
//! negotiate, so a change opens the microphone anew; in a negotiated call the device stays open
//! (`tests/call-sfu`, the echo proof).

use gst::prelude::*;
use gstreamer as gst;
use papo_call::{GstreamerMediaFactory, MediaDevices, ReceiveSlots};
use papo_sdk::{
    AudioProcessing, CallAttemptId, CaptureState, InitialMediaSettings, MediaCommand,
    MediaEngineFactory, MediaLease, MediaReportKind, MediaReportSink, MediaWarning,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc;

/// Whether `webrtcdsp` is here to test. It is optional, and Ubuntu 24.04's plugins-bad lacks it:
/// a test that needs it then says it was not run.
fn webrtcdsp_here() -> bool {
    papo_call::init_gstreamer().unwrap();
    let here = papo_call::audio_processing_available();
    if !here {
        eprintln!("not run: webrtcdsp is not installed");
    }
    here
}

/// A silent microphone and a discarding speaker, with every microphone handed out remembered.
#[derive(Default)]
struct Host {
    microphones: Mutex<Vec<gst::glib::WeakRef<gst::Element>>>,
}

impl Host {
    fn opened(&self) -> usize {
        self.microphones.lock().unwrap().len()
    }

    /// The graph the open microphone sits in.
    fn graph(&self) -> gst::Bin {
        let microphones = self.microphones.lock().unwrap();
        let open = microphones
            .iter()
            .rev()
            .find_map(gst::glib::WeakRef::upgrade)
            .expect("a microphone is open");
        open.parent()
            .and_then(|parent| parent.downcast::<gst::Bin>().ok())
            .expect("the microphone is in the call's graph")
    }
}

impl MediaDevices for Host {
    fn microphone(&self) -> Option<gst::Element> {
        let silence = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .property_from_str("wave", "silence")
            .build()
            .ok()?;
        self.microphones.lock().unwrap().push(silence.downgrade());
        Some(silence)
    }

    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .ok()
    }
}

/// The elements of `factory` in `graph`.
fn made_by(graph: &gst::Bin, factory: &str) -> Vec<gst::Element> {
    graph
        .iterate_elements()
        .into_iter()
        .filter_map(Result::ok)
        .filter(|element| element.factory().is_some_and(|made| made.name() == factory))
        .collect()
}

struct Call {
    lease: Box<dyn MediaLease>,
    reports: mpsc::Receiver<papo_sdk::MediaReport>,
}

impl Call {
    async fn start(host: &Arc<Host>, processing: AudioProcessing) -> Self {
        let factory = GstreamerMediaFactory::new(host.clone(), ReceiveSlots::default());
        let (sink, reports) = MediaReportSink::channel(64);
        let settings = InitialMediaSettings {
            processing,
            ..InitialMediaSettings::default()
        };
        let lease = factory
            .start(CallAttemptId::from_raw(1), vec![], settings, sink)
            .await
            .unwrap();
        Self { lease, reports }
    }

    /// Sends `command` and waits for the microphone update that closes it.
    async fn mic_state(&mut self, command: MediaCommand) -> CaptureState {
        self.lease.send(command).unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let report = self.reports.recv().await.expect("the lease reports");
                if let MediaReportKind::MicCapture(state) = report.kind {
                    return state;
                }
            }
        })
        .await
        .expect("a microphone update")
    }

    /// Sends `command` and waits until the engine has handled it: a mute that changes nothing
    /// is answered after everything sent before it.
    async fn settle(&mut self, command: MediaCommand) {
        self.lease.send(command).unwrap();
        self.mic_state(MediaCommand::SetMuted { muted: true }).await;
    }
}

const ECHO_ONLY: AudioProcessing = AudioProcessing {
    echo_cancellation: true,
    noise_suppression: false,
    noise_suppression_level: papo_sdk::NoiseSuppressionLevel::Low,
};

#[tokio::test]
async fn the_microphone_is_processed_against_its_own_calls_reference() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let mut call = Call::start(&host, ECHO_ONLY).await;
    let state = call
        .mic_state(MediaCommand::SetMuted { muted: false })
        .await;
    assert_eq!(state, CaptureState::Active);

    let graph = host.graph();
    let [reference] = made_by(&graph, "webrtcechoprobe").try_into().unwrap();
    let [processor] = made_by(&graph, "webrtcdsp").try_into().unwrap();
    assert_eq!(
        processor.property::<String>("probe"),
        reference.name().as_str()
    );
    assert!(processor.property::<bool>("echo-cancel"));
    assert!(!processor.property::<bool>("noise-suppression"));
    call.lease.stop();
}

#[tokio::test]
async fn a_change_of_processing_rebuilds_an_open_microphone_only() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let mut call = Call::start(&host, AudioProcessing::default()).await;

    // Muted: nothing to rebuild, nothing opened.
    call.settle(MediaCommand::SetAudioProcessing {
        processing: ECHO_ONLY,
    })
    .await;
    assert_eq!(host.opened(), 0);

    call.mic_state(MediaCommand::SetMuted { muted: false })
        .await;
    assert_eq!(host.opened(), 1);
    // The same switches again change nothing.
    call.settle(MediaCommand::SetAudioProcessing {
        processing: ECHO_ONLY,
    })
    .await;
    call.mic_state(MediaCommand::SetMuted { muted: false })
        .await;
    assert_eq!(host.opened(), 2, "muted and unmuted once more");

    let state = call
        .mic_state(MediaCommand::SetAudioProcessing {
            processing: AudioProcessing::OFF,
        })
        .await;
    assert_eq!(state, CaptureState::Active);
    assert_eq!(host.opened(), 3);
    let graph = host.graph();
    assert!(made_by(&graph, "webrtcdsp").is_empty());
    assert_eq!(made_by(&graph, "webrtcechoprobe").len(), 1);
    call.lease.stop();
}

#[tokio::test]
async fn a_failing_processor_costs_the_processing_not_the_microphone() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let mut call = Call::start(&host, AudioProcessing::default()).await;
    call.mic_state(MediaCommand::SetMuted { muted: false })
        .await;
    let [processor] = made_by(&host.graph(), "webrtcdsp").try_into().unwrap();

    gst::element_error!(processor, gst::StreamError::Failed, ["processing failed"]);
    let mut seen = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(report) = call.reports.recv().await {
            let done = matches!(report.kind, MediaReportKind::MicCapture(_));
            seen.push(report.kind);
            if done {
                return;
            }
        }
    })
    .await
    .expect("a microphone update");
    assert!(
        matches!(
            seen.as_slice(),
            [
                MediaReportKind::Warning(MediaWarning::AudioProcessingUnavailable),
                MediaReportKind::MicCapture(CaptureState::Active),
            ]
        ),
        "the processing warning, no fallback: {seen:?}"
    );
    assert_eq!(host.opened(), 2, "the same microphone, opened again");
    assert!(made_by(&host.graph(), "webrtcdsp").is_empty());

    // Processing stays off for the rest of the call: switching it changes nothing.
    call.settle(MediaCommand::SetAudioProcessing {
        processing: AudioProcessing::OFF,
    })
    .await;
    assert_eq!(host.opened(), 2);
    call.lease.stop();
}

#[tokio::test]
async fn a_detector_only_processor_failure_warns_about_speech_detection_not_processing() {
    if !webrtcdsp_here() || !papo_call::speech_detection_available() {
        return;
    }
    let host = Arc::new(Host::default());
    let mut call = Call::start(&host, AudioProcessing::OFF).await;
    call.settle(MediaCommand::SetMicGate(papo_sdk::MicGate {
        open: true,
        sends: papo_sdk::Sends::Speech,
    }))
    .await;
    call.mic_state(MediaCommand::SetMuted { muted: false })
        .await;
    let [processor] = made_by(&host.graph(), "webrtcdsp").try_into().unwrap();

    gst::element_error!(processor, gst::StreamError::Failed, ["detector failed"]);
    let mut seen = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(report) = call.reports.recv().await {
            let done = matches!(report.kind, MediaReportKind::MicCapture(_));
            seen.push(report.kind);
            if done {
                return;
            }
        }
    })
    .await
    .expect("a microphone update");
    assert!(
        matches!(
            seen.as_slice(),
            [
                MediaReportKind::Warning(MediaWarning::SpeechDetectionUnavailable),
                MediaReportKind::MicCapture(CaptureState::Active),
            ]
        ),
        "detector-only failure must not claim EC/NS failed: {seen:?}"
    );
    call.lease.stop();
}
