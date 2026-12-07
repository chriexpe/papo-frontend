//! Papo's GStreamer media: the implementation of the SDK's call media port, and the pieces a
//! client's message playback shares with it (the one GStreamer initialisation, decoded frames,
//! their colour and packing, and the sink that takes its sound into a call). The SDK owns
//! signalling and participant state; a client owns its playback pipelines and drawing.

mod audio;
mod audio_processing;
mod bandwidth_estimate;
mod call_input;
mod camera;
mod camera_capture;
mod camera_test;
mod capture;
mod cpu_video;
mod device_catalog;
mod device_choice;
mod device_route;
mod diagnostics;
mod encoder_compatibility;
mod engine;
mod graph_events;
mod gstreamer_init;
mod ice;
mod jitter_budget;
mod local_playback;
mod mic;
mod microphone_test;
mod negotiation;
mod opus_latency;
mod pipeline;
mod pipewire_camera;
pub mod platform;
mod publication;
mod receive_audio;
mod receive_video;
mod recording_graph;
mod recording_source;
mod round_trip;
mod screen;
mod screen_capture;
mod screen_source;
mod send_chain;
mod send_level;
mod send_line;
mod send_rate;
mod slots;
mod speaker;
mod synthetic_camera;
#[cfg(feature = "benchmark-telemetry")]
pub mod telemetry;
mod test_session;
mod test_sound;
mod transmission_gate;
mod transport_cc;
mod transport_metrics;
mod video_colour;
mod video_encoder;
mod video_pixels;
mod video_route;
mod voice_recorder;

pub use audio_processing::{audio_processing_available, speech_detection_available};
pub use camera_test::{CameraTest, CameraTestEnd};
pub use cpu_video::{ArrivalClock, CpuVideoDestination, CpuVideoFrame, CpuVideoFrameLease};
pub use device_catalog::{
    AudioDevice, AudioDeviceId, DeviceCatalog, DeviceCatalogUnavailable, DeviceChanges,
};
pub use device_choice::SelectedDevices;
pub use gstreamer_init::{GstreamerUnavailable, init_gstreamer};
pub use local_playback::{LocalPlayback, PlaybackRoute, PlaybackWatch, call_sink_refused};
pub use microphone_test::{MicrophoneTest, MicrophoneTestSettings};
pub use pipewire_camera::{CameraDevice, CameraDeviceId, list_cameras, open_camera};
pub use platform::{DeviceChoice, MediaDevices};
pub use screen_source::HostScreen;
pub use slots::ReceiveSlots;
pub use synthetic_camera::{
    SYNTHETIC_CAMERA_FRAMES_PER_SECOND, SyntheticCamera, SyntheticDetail, synthetic_camera,
    synthetic_camera_with, synthetic_frame_number,
};
pub use test_session::DeviceTests;
pub use test_sound::{TestSound, TestSoundUnavailable};
pub use video_colour::{ColourMatrix, ColourRange, ColourTransfer, VideoColour};
pub use video_pixels::{Nv12Planes, PackedBgra, PackedNv12, VideoPixelsError, VideoRotation};

use engine::{Engine, QUEUE_CAPACITY};
use papo_sdk::{
    CallAttemptId, IceServerConfig, InitialMediaSettings, MediaCommand, MediaEngineFactory,
    MediaLease, MediaLeaseError, MediaReport, MediaReportKind, MediaReportSink, MediaStartError,
    MediaStartFuture, Sends,
};
use platform::DefaultDevices;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, oneshot},
};
use tokio_util::sync::CancellationToken;
use transmission_gate::TransmissionGate;

/// Injectable GStreamer factory. Use with the SDK's asynchronous client runtime.
#[derive(Clone)]
pub struct GstreamerMediaFactory {
    devices: Arc<dyn MediaDevices>,
    slots: ReceiveSlots,
    local_playback: LocalPlayback,
    /// Calls' microphone lines, offered to the device tests.
    call_lines: test_session::CallLines,
}

impl Default for GstreamerMediaFactory {
    fn default() -> Self {
        Self::new(Arc::new(DefaultDevices), ReceiveSlots::default())
    }
}

impl GstreamerMediaFactory {
    /// Selects host devices and first-offer receive capacity for each lease.
    pub fn new(devices: Arc<dyn MediaDevices>, slots: ReceiveSlots) -> Self {
        Self {
            devices,
            slots,
            local_playback: LocalPlayback::new(),
            call_lines: test_session::CallLines::default(),
        }
    }

    /// The device tests of the settings (Test microphone, Play a test sound), on this factory's
    /// devices, aware of its calls. Make it after [`Self::with_local_playback`], so the test
    /// sound goes through the calls players' sound goes through.
    #[must_use]
    pub fn device_tests(&self) -> DeviceTests {
        DeviceTests::new(
            Arc::clone(&self.devices),
            self.local_playback.clone(),
            self.call_lines.clone(),
        )
    }

    /// Offers each call's output to the client's players sharing `local_playback`, so what they
    /// play is in the call's echo reference.
    #[must_use]
    pub fn with_local_playback(mut self, local_playback: LocalPlayback) -> Self {
        self.local_playback = local_playback;
        self
    }
}

struct Lease {
    tx: mpsc::Sender<MediaCommand>,
    /// The microphone's transmission gate, set here as soon as the SDK says, never queued
    /// behind the engine's other commands.
    gate: TransmissionGate,
    /// Whether the gate last passed on to the engine wanted speech detected.
    detects_speech: AtomicBool,
    stop: CancellationToken,
    /// A `DevicesChanged` waits in the queue. The engine reads the current choice and list
    /// when it handles one, so a burst of notifications needs only one queued.
    devices_queued: Arc<AtomicBool>,
}

impl MediaLease for Lease {
    fn send(&self, command: MediaCommand) -> Result<(), MediaLeaseError> {
        if self.stop.is_cancelled() {
            return Err(MediaLeaseError::Closed);
        }
        if let MediaCommand::SetMicGate(gate) = command {
            self.gate.set(gate);
            // The engine hears the gate only when speech detection became wanted or unwanted:
            // that may change how the microphone's capture is built.
            let detects = gate.sends == Sends::Speech;
            if self.detects_speech.swap(detects, Ordering::AcqRel) == detects {
                return Ok(());
            }
        }
        let devices = matches!(command, MediaCommand::DevicesChanged);
        if devices && self.devices_queued.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        self.tx.try_send(command).map_err(|error| {
            if devices {
                self.devices_queued.store(false, Ordering::Release);
            }
            match error {
                mpsc::error::TrySendError::Full(_) => MediaLeaseError::Full,
                mpsc::error::TrySendError::Closed(_) => MediaLeaseError::Closed,
            }
        })
    }

    fn stop(&self) {
        self.stop.cancel();
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.stop();
    }
}

impl MediaEngineFactory for GstreamerMediaFactory {
    fn start(
        &self,
        attempt: CallAttemptId,
        ice: Vec<IceServerConfig>,
        settings: InitialMediaSettings,
        reports: MediaReportSink,
    ) -> MediaStartFuture {
        let factory = self.clone();
        Box::pin(async move {
            let runtime = Handle::try_current().map_err(|_| MediaStartError::Internal)?;
            let (tx, rx) = mpsc::channel(QUEUE_CAPACITY);
            let (ready, started) = oneshot::channel();
            let stop = CancellationToken::new();
            let devices_queued = Arc::new(AtomicBool::new(false));
            let gate = TransmissionGate::new(settings.mic_gate);
            let lease = Lease {
                tx,
                gate: gate.clone(),
                detects_speech: AtomicBool::new(settings.mic_gate.sends == Sends::Speech),
                stop: stop.clone(),
                devices_queued: Arc::clone(&devices_queued),
            };
            let worker_reports = reports.clone();
            let capture_workers = tokio_util::task::TaskTracker::new();
            let engine_captures = capture_workers.clone();
            let worker = runtime.clone().spawn_blocking(move || {
                if ready.is_closed() {
                    return false;
                }
                let engine = Engine::new(
                    factory,
                    ice,
                    settings,
                    &stop,
                    devices_queued,
                    &gate,
                    engine_captures,
                );
                match engine {
                    Ok(mut engine) => {
                        if ready.send(Ok(())).is_ok() {
                            let _entered = runtime.enter();
                            let result =
                                runtime.block_on(engine.run(rx, &stop, attempt, &worker_reports));
                            stop.cancel();
                            let drained = engine.drain(Some(&runtime));
                            drop(engine);
                            return finish_worker(
                                result,
                                &runtime,
                                attempt,
                                &worker_reports,
                                drained,
                            );
                        }
                        engine.drain(None)
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        false
                    }
                }
            });
            tokio::spawn(async move {
                let drained = worker.await;
                // Only the engine submits capture opens and stale-result disposals. Its exit
                // seals that set, even when a native state transition is still blocked.
                capture_workers.close();
                capture_workers.wait().await;
                if let Ok(true) = drained {
                    let _ = reports
                        .send(MediaReport {
                            attempt,
                            kind: MediaReportKind::Drained,
                        })
                        .await;
                }
            });
            started.await.map_err(|_| MediaStartError::Internal)??;
            Ok(Box::new(lease) as Box<dyn MediaLease>)
        })
    }
}

fn finish_worker(
    outcome: pipeline::MediaResult<()>,
    runtime: &Handle,
    attempt: CallAttemptId,
    reports: &MediaReportSink,
    drained: bool,
) -> bool {
    if let Err(error) = outcome {
        diagnostics::fatal(error);
        let _ = runtime.block_on(reports.send(MediaReport {
            attempt,
            kind: MediaReportKind::Fatal(error),
        }));
    }
    drained
}

#[cfg(test)]
mod capture_startup_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_of_device_changes_takes_one_queue_slot() {
        let (tx, mut rx) = mpsc::channel(2);
        let lease = Lease {
            tx,
            gate: TransmissionGate::new(papo_sdk::MicGate::OPEN),
            detects_speech: AtomicBool::new(false),
            stop: CancellationToken::new(),
            devices_queued: Arc::new(AtomicBool::new(false)),
        };
        for _ in 0..10 {
            assert_eq!(lease.send(MediaCommand::DevicesChanged), Ok(()));
        }
        assert_eq!(lease.send(MediaCommand::SetMuted { muted: true }), Ok(()));
        assert!(matches!(rx.try_recv(), Ok(MediaCommand::DevicesChanged)));
        assert!(matches!(rx.try_recv(), Ok(MediaCommand::SetMuted { .. })));
        assert!(rx.try_recv().is_err());

        // Once the engine takes it up, the next change queues again.
        lease.devices_queued.store(false, Ordering::Release);
        assert_eq!(lease.send(MediaCommand::DevicesChanged), Ok(()));
        assert!(matches!(rx.try_recv(), Ok(MediaCommand::DevicesChanged)));
    }
}
