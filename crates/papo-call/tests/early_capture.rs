//! A microphone opened while the send line takes no data yet (before negotiation) must still close,
//! and the lease must still drain: closing never waits on the parked line.

use gstreamer as gst;
use papo_call::{GstreamerMediaFactory, MediaDevices, ReceiveSlots};
use papo_sdk::{
    CallAttemptId, CaptureState, InitialMediaSettings, MediaCommand, MediaEngineFactory,
    MediaLease, MediaReport, MediaReportKind, MediaReportSink,
};
use std::{sync::Arc, time::Duration};
use tokio::sync::mpsc;

struct Live;

impl MediaDevices for Live {
    fn microphone(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .build()
            .ok()
    }

    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .ok()
    }
}

/// A lease whose send line has stopped taking data, with its microphone open.
async fn open_after_the_line_parked() -> (Box<dyn MediaLease>, mpsc::Receiver<MediaReport>) {
    let factory = GstreamerMediaFactory::new(Arc::new(Live), ReceiveSlots::default());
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
    // The un-negotiated line parks within a few buffers; a second is well past that.
    tokio::time::sleep(Duration::from_secs(1)).await;
    lease.send(MediaCommand::SetMuted { muted: false }).unwrap();
    assert_eq!(next_capture(&mut reports).await, CaptureState::Active);
    tokio::time::sleep(Duration::from_millis(300)).await;
    (lease, reports)
}

async fn next_capture(reports: &mut mpsc::Receiver<MediaReport>) -> CaptureState {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let report = reports.recv().await.expect("reports");
            match report.kind {
                MediaReportKind::MicCapture(state) => return state,
                MediaReportKind::Fatal(error) => panic!("call ended: {error:?}"),
                _ => {}
            }
        }
    })
    .await
    .expect("a capture report within 5 s")
}

async fn drained(lease: &dyn MediaLease, reports: &mut mpsc::Receiver<MediaReport>) {
    lease.stop();
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(report) = reports.recv().await {
            match report.kind {
                MediaReportKind::Drained => return,
                MediaReportKind::Fatal(error) => panic!("call ended: {error:?}"),
                _ => {}
            }
        }
        panic!("reports closed without Drained");
    })
    .await
    .expect("drained within 5 s");
}

#[tokio::test]
async fn muting_closes_a_microphone_opened_before_negotiation() {
    let (lease, mut reports) = open_after_the_line_parked().await;
    lease.send(MediaCommand::SetMuted { muted: true }).unwrap();
    assert_eq!(next_capture(&mut reports).await, CaptureState::Inactive);
    lease.send(MediaCommand::SetMuted { muted: false }).unwrap();
    assert_eq!(next_capture(&mut reports).await, CaptureState::Active);
    drained(lease.as_ref(), &mut reports).await;
}

#[tokio::test]
async fn leaving_drains_with_a_microphone_opened_before_negotiation() {
    let (lease, mut reports) = open_after_the_line_parked().await;
    drained(lease.as_ref(), &mut reports).await;
}
