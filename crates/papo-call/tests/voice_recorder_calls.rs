//! The voice recorder beside a call, on the synthetic host: a call's open microphone refuses a
//! recording; a muted call is left alone, and its unmute takes the microphone back, the
//! recording kept.

mod recording_host;

use papo_call::GstreamerMediaFactory;
use papo_sdk::{
    CallAttemptId, InitialMediaSettings, MediaCommand, MediaEngineFactory, MediaLease,
    MediaReportKind, MediaReportSink, RecorderEnd, RecorderRefusal, SinkEnding, VoiceRecorder,
    recording_sink,
};
use recording_host::{BUDGET, Host, SETTINGS, eventually, factory, start};
use std::{sync::Arc, time::Duration};
use tokio::sync::mpsc;

struct Call {
    lease: Box<dyn MediaLease>,
    reports: mpsc::Receiver<papo_sdk::MediaReport>,
}

async fn call(factory: &GstreamerMediaFactory) -> Call {
    let (sink, reports) = MediaReportSink::channel(64);
    let lease = MediaEngineFactory::start(
        factory,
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

    /// Whether the call reported its microphone open since last asked.
    fn microphone_opened(&mut self) -> bool {
        let mut opened = false;
        while let Ok(report) = self.reports.try_recv() {
            opened |= matches!(
                report.kind,
                MediaReportKind::MicCapture(papo_sdk::CaptureState::Active)
            );
        }
        opened
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_s_open_microphone_refuses_a_recording() {
    let host = Arc::new(Host::default());
    let factory = factory(&host);
    let call = call(&factory).await;
    call.lease
        .send(MediaCommand::SetMuted { muted: false })
        .unwrap();
    assert!(eventually(|| host.open_microphones().len() == 1));
    let (sink, _probe) = recording_sink(BUDGET);
    assert_eq!(
        factory.record(SETTINGS, sink).err(),
        Some(RecorderRefusal::MicrophoneBusy)
    );
    call.end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_muted_call_is_left_alone_and_its_unmute_takes_the_microphone_back() {
    let host = Arc::new(Host {
        exclusive: true,
        ..Host::default()
    });
    let factory = factory(&host);
    let mut call = call(&factory).await;
    let (lease, mut probe) = start(&factory);
    let reader = tokio::task::spawn_blocking(move || probe.read_to_end());
    assert!(eventually(|| host.open_microphones().len() == 1));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !call.microphone_opened(),
        "recording never opens the call's microphone"
    );

    call.lease
        .send(MediaCommand::SetMuted { muted: false })
        .unwrap();
    let (_, ending) = reader.await.unwrap();
    assert!(
        matches!(
            ending,
            Some(SinkEnding::Finished {
                end: RecorderEnd::MicrophoneTaken,
                ..
            })
        ),
        "kept: {ending:?}"
    );
    // The device that can't be open twice went to the call.
    assert!(eventually(|| call.microphone_opened()));
    assert_eq!(host.open_microphones().len(), 1);
    drop(lease);
    call.end().await;
}
