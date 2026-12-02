//! A call through a real engine on papo-call's synthetic camera, for the camera's tests: the
//! devices it opens, the call's commands and reports, and the frames a preview gets.

use gst::prelude::*;
use gstreamer as gst;
use papo_call::{
    CpuVideoDestination, CpuVideoFrameLease, GstreamerMediaFactory, MediaDevices, ReceiveSlots,
    synthetic_camera, synthetic_frame_number,
};
use papo_sdk::{
    CallAttemptId, CameraFacing, CaptureState, InitialMediaSettings, MediaCommand,
    MediaEngineFactory, MediaLease, MediaReport, MediaReportKind, MediaReportSink, Uuid,
    VideoCodec, VideoDestination, VideoDestinationId, VideoKind, VideoTarget,
};
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc;

/// The synthetic camera, counting how often it is opened and keeping the latest, or none at all.
#[derive(Default)]
pub struct Cameras {
    pub missing: AtomicBool,
    pub opened: AtomicUsize,
    /// The host's camera choice, as `MediaDevices::camera_selection`.
    pub selection: std::sync::atomic::AtomicU64,
    pub latest: Mutex<Option<gst::Element>>,
}

impl Cameras {
    pub fn opened(&self) -> usize {
        self.opened.load(Ordering::Relaxed)
    }

    /// Makes the open camera fail as another application taking it would.
    pub fn taken_away(&self) {
        let latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        let camera = latest.as_ref().expect("a camera was opened");
        let error = gst::message::Error::builder(gst::ResourceError::Busy, "taken")
            .src(camera)
            .build();
        assert!(camera.post_message(error).is_ok());
    }
}

impl MediaDevices for Cameras {
    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink")
            .property("sync", false)
            .property("async", false)
            .build()
            .ok()
    }

    fn microphone(&self) -> Option<gst::Element> {
        None
    }

    fn camera_selection(&self) -> u64 {
        self.selection.load(Ordering::Relaxed)
    }

    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        self.opened.fetch_add(1, Ordering::Relaxed);
        if self.missing.load(Ordering::Relaxed) {
            return None;
        }
        let camera = synthetic_camera()?;
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(camera.clone());
        Some(camera)
    }
}

/// The media factory over `cameras`.
pub fn factory(cameras: &Arc<Cameras>) -> GstreamerMediaFactory {
    GstreamerMediaFactory::new(
        Arc::clone(cameras) as Arc<dyn MediaDevices>,
        ReceiveSlots::default(),
    )
}

/// How long a report may take: several calls' graphs share a CI runner's two cores.
pub const PATIENCE: Duration = Duration::from_secs(15);

pub struct Call {
    pub lease: Box<dyn MediaLease>,
    pub reports: mpsc::Receiver<MediaReport>,
}

impl Call {
    /// A call whose room codec is known and whose offer went out, with no answer: nobody
    /// receives anything from it.
    pub async fn start(cameras: &Arc<Cameras>) -> Self {
        Self::start_from(&factory(cameras)).await
    }

    /// As [`Call::start`], from `factory` (whose device tests a test also uses).
    pub async fn start_from(factory: &GstreamerMediaFactory) -> Self {
        let (sink, reports) = MediaReportSink::channel(256);
        let lease = factory
            .start(
                CallAttemptId::from_raw(1),
                vec![],
                InitialMediaSettings::default(),
                sink,
            )
            .await
            .unwrap();
        let mut call = Self { lease, reports };
        call.send(MediaCommand::StartNegotiation {
            video_codec: VideoCodec::Vp8,
        });
        call.next(|kind| matches!(kind, MediaReportKind::LocalOffer { .. }))
            .await;
        call
    }

    pub fn send(&self, command: MediaCommand) {
        self.lease.send(command).unwrap();
    }

    /// The next report `wanted` accepts, within [`PATIENCE`]; a fatal one fails the test.
    pub async fn next(&mut self, wanted: impl Fn(&MediaReportKind) -> bool) -> MediaReportKind {
        tokio::time::timeout(PATIENCE, async {
            loop {
                let report = self.reports.recv().await.expect("reports");
                if let MediaReportKind::Fatal(error) = report.kind {
                    panic!("call ended: {error:?}");
                }
                if wanted(&report.kind) {
                    return report.kind;
                }
            }
        })
        .await
        .expect("the report in time")
    }

    pub async fn camera_state(&mut self) -> CaptureState {
        match self
            .next(|kind| matches!(kind, MediaReportKind::CameraCapture(_)))
            .await
        {
            MediaReportKind::CameraCapture(state) => state,
            _ => unreachable!(),
        }
    }

    /// Every report that arrives within `span`.
    pub async fn reports_within(&mut self, span: Duration) -> Vec<MediaReportKind> {
        let mut seen = Vec::new();
        let _ = tokio::time::timeout(span, async {
            while let Some(report) = self.reports.recv().await {
                seen.push(report.kind);
            }
        })
        .await;
        seen
    }

    pub async fn drain(mut self) {
        self.lease.stop();
        self.next(|kind| matches!(kind, MediaReportKind::Drained))
            .await;
    }
}

pub fn preview(raw: u64) -> Arc<CpuVideoDestination> {
    Arc::new(CpuVideoDestination::new(
        VideoDestinationId::from_raw(raw),
        VideoTarget {
            participant: Uuid::nil(),
            kind: VideoKind::Camera,
        },
    ))
}

pub fn show(destination: &Arc<CpuVideoDestination>) -> MediaCommand {
    MediaCommand::SetLocalPreview {
        destination: Some(Arc::clone(destination) as Arc<dyn VideoDestination>),
    }
}

/// The next frame `destination` gets, within 3 s.
pub async fn next_frame(destination: &CpuVideoDestination) -> CpuVideoFrameLease {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(frame) = destination.take() {
                return frame;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("a frame within 3 s")
}

/// The frame numbers of the frames `destination` gets over `span`, in order.
pub async fn numbers_over(destination: &CpuVideoDestination, span: Duration) -> Vec<u16> {
    let mut numbers = Vec::new();
    let until = tokio::time::Instant::now() + span;
    while tokio::time::Instant::now() < until {
        if let Some(frame) = destination.take() {
            numbers.push(
                frame
                    .with_planes(synthetic_frame_number)
                    .expect("an NV12 frame")
                    .expect("a stamped frame"),
            );
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    numbers
}
