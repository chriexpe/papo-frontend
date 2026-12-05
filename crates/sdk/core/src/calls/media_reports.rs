//! Attempt-fenced media engine report dispatch for `SessionCalls`.
//! Turns local offers/answers/candidates into ordered voice FIFO commands and tracks transport/capture.

use papo_api::gateway::Command;
use std::sync::Arc;

use super::{
    camera::clear_camera_warnings,
    connection_quality::{ConnectionMetrics, QualityTracker},
    coordinator::{CoordinatorState, SessionCalls, SideEffects},
    fifo::QueuedVoiceCommand,
    media_port::{
        CaptureState, MediaFatalError, MediaReport, MediaReportKind, MediaTransportState,
        MediaWarning,
    },
    mic_gate,
    model::{AudioDeviceKind, CallEndReason, CallPhase, CallWarning, FallbackReason},
};

impl SessionCalls {
    /// Processes an attempt-tagged report emitted by the media engine.
    pub(crate) fn on_media_report(
        self: &Arc<Self>,
        report: MediaReport,
        runtime: &tokio::runtime::Handle,
    ) {
        if matches!(report.kind, MediaReportKind::Drained) {
            {
                let mut guard = self
                    .state
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.draining_attempts.remove(&report.attempt);
            }
            self.client_lease.mark_drained(report.attempt);
            return;
        }

        let mut effects = SideEffects::default();
        {
            let mut guard = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.apply_media_report_locked(&mut guard, report, &mut effects);
        }
        self.execute_effects(effects, runtime);
    }

    fn apply_media_report_locked(
        &self,
        guard: &mut CoordinatorState,
        report: MediaReport,
        effects: &mut SideEffects,
    ) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        if active.attempt != report.attempt || !active.phase.is_active() {
            return;
        }
        let channel_str = active.channel.to_string();
        let attempt = active.attempt;
        let generation = active.generation;
        let joined = matches!(active.phase, CallPhase::Joined | CallPhase::Connected);
        match report.kind {
            MediaReportKind::LocalOffer { sdp, publishing } if joined => {
                self.send_offer_locked(guard, sdp, publishing, effects);
            }
            MediaReportKind::LocalAnswer { sdp } if joined => {
                let _ = self.enqueue_wire_locked(
                    guard,
                    QueuedVoiceCommand {
                        generation,
                        attempt,
                        command: Command::VoiceAnswer {
                            channel_id: channel_str,
                            sdp,
                        },
                        allow_after_end: false,
                    },
                    effects,
                );
            }
            MediaReportKind::LocalIceCandidate {
                candidate,
                sdp_mid,
                sdp_mline_index,
            } if joined => {
                let _ = self.enqueue_wire_locked(
                    guard,
                    QueuedVoiceCommand {
                        generation,
                        attempt,
                        command: Command::VoiceIceCandidate {
                            channel_id: channel_str,
                            candidate,
                            sdp_mid,
                            sdp_mline_index,
                        },
                        allow_after_end: false,
                    },
                    effects,
                );
            }
            MediaReportKind::TransportState(state) => {
                self.apply_transport_state_locked(guard, state, effects);
            }
            MediaReportKind::MicCapture(state) => {
                mic_gate::capture_reported_locked(guard, state, effects);
                self.publish_active_locked(guard);
            }
            MediaReportKind::CameraCapture(state) => {
                active.camera_capture = state;
                if state == CaptureState::Active {
                    clear_camera_warnings(active);
                }
                self.publish_active_locked(guard);
            }
            MediaReportKind::CameraFailed { failure, request } => {
                self.apply_camera_failed_locked(guard, failure, request);
            }
            MediaReportKind::Warning(warning) => {
                active.push_warning(map_media_warning(warning));
                self.publish_active_locked(guard);
            }
            MediaReportKind::DeviceFallback { device, reason } => {
                if device == AudioDeviceKind::Microphone {
                    mic_gate::microphone_replaced_locked(guard, effects);
                }
                self.apply_device_fallback_locked(guard, device, reason);
            }
            MediaReportKind::RoundTrip { .. } | MediaReportKind::ConnectionMetrics(_) => {
                self.apply_measured_locked(guard, &report.kind);
            }
            MediaReportKind::SendAdaptation(_) | MediaReportKind::CameraTransmission(_) => {
                self.apply_sending_locked(guard, &report.kind);
            }
            MediaReportKind::ScreenTransmission {
                transmission,
                request,
            } => {
                self.apply_screen_transmission_locked(guard, transmission, request);
            }
            MediaReportKind::ScreenShareEnded { end, request } => {
                self.apply_screen_share_ended_locked(guard, end, request, effects);
            }
            MediaReportKind::Fatal(error) => {
                self.finish_active_locked(guard, map_media_fatal(error), true, effects);
            }
            MediaReportKind::LocalOffer { .. }
            | MediaReportKind::LocalAnswer { .. }
            | MediaReportKind::LocalIceCandidate { .. }
            | MediaReportKind::Drained => {}
        }
    }

    /// Warns while the system default stands in for `device`, saying why.
    fn apply_device_fallback_locked(
        &self,
        guard: &mut CoordinatorState,
        device: AudioDeviceKind,
        reason: Option<FallbackReason>,
    ) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        let warning = match device {
            AudioDeviceKind::Microphone => CallWarning::MicrophoneFellBack,
            AudioDeviceKind::Speaker => CallWarning::SpeakerFellBack,
        };
        // One fallback warning per device: a new reason replaces the old one.
        for previous in [FallbackReason::Unavailable, FallbackReason::Disconnected] {
            active.clear_warning(warning(previous));
        }
        if let Some(reason) = reason {
            active.push_warning(warning(reason));
        }
        self.publish_active_locked(guard);
    }

    /// Shows how the engine sends: whether it adapts, and whether the published camera is sent
    /// (none while the camera is off), publishing only a change.
    fn apply_sending_locked(&self, guard: &mut CoordinatorState, kind: &MediaReportKind) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        let changed = match *kind {
            MediaReportKind::SendAdaptation(adaptation) => {
                let changed = active.send_adaptation != Some(adaptation);
                active.send_adaptation = Some(adaptation);
                changed
            }
            MediaReportKind::CameraTransmission(transmission) => {
                let shown = active.settings.camera_on.then_some(transmission);
                let changed = active.camera_transmission != shown;
                active.camera_transmission = shown;
                changed
            }
            _ => false,
        };
        if changed {
            self.publish_active_locked(guard);
        }
    }

    /// Takes the connection's measurements: the round trip, or a statistics window's metrics.
    fn apply_measured_locked(&self, guard: &mut CoordinatorState, kind: &MediaReportKind) {
        match *kind {
            MediaReportKind::RoundTrip { round_trip_ms } => {
                self.apply_round_trip_locked(guard, round_trip_ms);
            }
            MediaReportKind::ConnectionMetrics(metrics) => {
                self.apply_connection_metrics_locked(guard, metrics);
            }
            _ => {}
        }
    }

    /// Shows `round_trip_ms` while connected, publishing only a change.
    fn apply_round_trip_locked(&self, guard: &mut CoordinatorState, round_trip_ms: u32) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        let measured = Some(round_trip_ms);
        if active.transport == MediaTransportState::Connected && active.round_trip_ms != measured {
            active.round_trip_ms = measured;
            self.publish_active_locked(guard);
        }
    }

    /// Takes one window's `metrics` while connected: shows them, and the quality across
    /// windows; publishes when either changed (about every window, 2 s).
    fn apply_connection_metrics_locked(
        &self,
        guard: &mut CoordinatorState,
        metrics: ConnectionMetrics,
    ) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        if active.transport != MediaTransportState::Connected {
            return;
        }
        let quality_before = active.quality.quality();
        let quality_changed = active.quality.window(&metrics) != quality_before;
        let metrics_changed = active.connection_metrics.replace(metrics) != Some(metrics);
        if quality_changed || metrics_changed {
            self.publish_active_locked(guard);
        }
    }

    fn apply_transport_state_locked(
        &self,
        guard: &mut CoordinatorState,
        state: MediaTransportState,
        effects: &mut SideEffects,
    ) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        active.transport = state;
        // A round trip, and the quality, belong to the connection they were measured on.
        if state != MediaTransportState::Connected {
            active.round_trip_ms = None;
            active.connection_metrics = None;
            active.quality = QualityTracker::default();
        }
        match state {
            MediaTransportState::Connected => {
                if active.phase == CallPhase::Joined {
                    active.phase = CallPhase::Connected;
                }
                active.clear_warning(CallWarning::IceDisconnected);
                self.publish_active_locked(guard);
            }
            MediaTransportState::Disconnected => {
                active.push_warning(CallWarning::IceDisconnected);
                self.publish_active_locked(guard);
            }
            MediaTransportState::Failed | MediaTransportState::Closed => {
                self.finish_active_locked(guard, CallEndReason::NegotiationFailed, true, effects);
            }
            MediaTransportState::New | MediaTransportState::Connecting => {
                self.publish_active_locked(guard);
            }
        }
    }
}

const fn map_media_warning(warning: MediaWarning) -> CallWarning {
    match warning {
        MediaWarning::MicrophoneUnavailable => CallWarning::MicrophoneUnavailable,
        MediaWarning::CodecFallback => CallWarning::CodecFallback,
        MediaWarning::IceDisconnected => CallWarning::IceDisconnected,
        MediaWarning::AudioProcessingUnavailable => CallWarning::AudioProcessingUnavailable,
        MediaWarning::SpeechDetectionUnavailable => CallWarning::SpeechDetectionUnavailable,
    }
}

const fn map_media_fatal(error: MediaFatalError) -> CallEndReason {
    match error {
        MediaFatalError::UnsupportedCodec => CallEndReason::CodecUnsupported,
        MediaFatalError::DeviceError => CallEndReason::DeviceUnavailable,
        MediaFatalError::NegotiationFailed
        | MediaFatalError::TransportFailed
        | MediaFatalError::Internal => CallEndReason::NegotiationFailed,
    }
}
