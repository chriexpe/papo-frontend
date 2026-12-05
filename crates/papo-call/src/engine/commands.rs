//! The engine's side of the SDK's commands (`MediaCommand`): negotiation, the microphone and
//! sound settings, devices, the camera and the receive plan, each applied to the graph by the
//! part that owns it; and the Test microphone's capture let go before the call opens its own.

use super::{Engine, TEST_YIELD};
use crate::{
    negotiation::{Candidate, Codec, opus_receive_caps, wait_for_rtp},
    pipeline::MediaResult,
};
use papo_sdk::{MediaCommand, MediaFatalError, MediaReportKind, SendAdaptation, Sends};
use std::sync::atomic::Ordering;

impl Engine {
    pub(super) async fn command(
        &mut self,
        command: MediaCommand,
    ) -> MediaResult<Vec<MediaReportKind>> {
        if self.opens_microphone(&command) {
            self.yield_test_microphone().await;
        }
        let mut reports = Vec::new();
        match command {
            MediaCommand::StartNegotiation { video_codec } => {
                if self.codec.is_some() {
                    return Err(MediaFatalError::NegotiationFailed);
                }
                let codec = Codec::try_from(video_codec)?;
                self.codec = Some(codec);
                if !self.estimate.available() {
                    self.report_adaptation(SendAdaptation::Unavailable, &mut reports);
                }
                self.camera.set_codec(codec);
                self.screen.set_codec(codec);
                for _ in 0..self.slots.video {
                    self.negotiation.receive_line(&codec.receive_caps())?;
                }
                // Microphones first, then shares' sound: the SFU assigns them in this order.
                for _ in 0..self.slots.audio + self.slots.screen_audio {
                    self.negotiation.receive_line(&opus_receive_caps())?;
                }
                self.mic_capture(&mut reports);
                wait_for_rtp(&self.mic.rtp).await?;
                reports.push(self.offer().await?);
                // A preview can open now; publication waits for the answer.
                self.update_publications(&mut reports).await?;
            }
            MediaCommand::RemoteAnswer { ref sdp } | MediaCommand::RemoteOffer { ref sdp } => {
                let is_offer = matches!(command, MediaCommand::RemoteOffer { .. });
                if !is_offer {
                    // Before the publications reconcile: one offered earlier is answered.
                    let now = std::time::Instant::now();
                    self.camera.answered(now);
                    self.screen.answered(now);
                }
                let codec = self.codec.ok_or(MediaFatalError::NegotiationFailed)?;
                reports.extend(self.negotiation.apply_remote(sdp, is_offer, codec).await?);
                // Without feedback on the microphone's line, nothing moves the estimate.
                if !self.negotiation.sends_feedback() {
                    self.report_adaptation(SendAdaptation::Unavailable, &mut reports);
                }
                self.update_publications(&mut reports).await?;
            }
            MediaCommand::RemoteIceCandidate {
                candidate,
                sdp_mid,
                sdp_mline_index,
            } => {
                self.negotiation.candidate(Candidate {
                    text: candidate,
                    mid: sdp_mid,
                    index: sdp_mline_index,
                })?;
            }
            MediaCommand::SetSoundOff { off } => self.audio.set_sound_off(off),
            MediaCommand::SetVolumes { volumes } => {
                self.mic.set_input_volume(volumes.input_percent);
                self.audio.set_output_volume(volumes.output_percent);
            }
            // The lease sets the valve itself, at once (`transmission_gate.rs`), and passes the
            // gate on only when speech detection became wanted or unwanted.
            MediaCommand::SetMicGate(gate) => {
                let wanted = gate.sends == Sends::Speech;
                self.mic
                    .detect_speech(&self.graph, self.devices.as_ref(), wanted, &mut reports)
                    .await;
            }
            MediaCommand::SetAudioProcessing { processing } => {
                let devices = self.devices.as_ref();
                self.mic
                    .set_processing(&self.graph, devices, processing, &mut reports)
                    .await;
            }
            MediaCommand::SetMuted { muted } => {
                self.settings.muted = muted;
                self.mic_capture(&mut reports);
            }
            MediaCommand::DevicesChanged => {
                // Cleared first: a change while this one is handled queues another.
                self.devices_queued.store(false, Ordering::Release);
                let speaker = self
                    .audio
                    .update_speaker(&self.graph, self.devices.as_ref())
                    .await?;
                reports.extend(speaker.fallback);
                // Before negotiation a closed microphone opens with the offer, as it always has;
                // a device change never opens it sooner.
                let closed_until_offer = self.codec.is_none() && !self.mic.is_open();
                let muted = self.settings.muted || closed_until_offer;
                let (graph, devices) = (&self.graph, self.devices.as_ref());
                let moved = speaker.moved;
                self.mic
                    .devices_changed(graph, devices, muted, moved, &mut reports)
                    .await;
                // Another camera chosen reopens an open camera.
                self.update_publications(&mut reports).await?;
            }
            MediaCommand::SetCamera { on, request } => {
                self.camera.set_publish(on, request);
                self.update_publications(&mut reports).await?;
            }
            MediaCommand::CameraAnnounced { announced } => {
                crate::diagnostics::camera_announced(announced);
                self.camera.announced(announced, std::time::Instant::now());
                // Announced, the publication may be suspended, and is shown as sent.
                self.fit_video(&mut reports).await?;
            }
            MediaCommand::SetScreenShare { source, request } => {
                self.screen.set_share(source, request);
                // The SDK shows each new request as starting: its transmission is said anew,
                // even when it continues the last on the same line.
                self.screen_transmission = None;
                self.update_publications(&mut reports).await?;
            }
            MediaCommand::ScreenAnnounced { announced } => {
                crate::diagnostics::screen_announced(announced);
                self.screen.announced(announced, std::time::Instant::now());
                // Announced, the share is shown as sent.
                self.report_screen_transmission(&mut reports);
            }
            MediaCommand::SetCameraFacing { facing } => {
                self.camera.set_facing(facing);
                self.update_publications(&mut reports).await?;
            }
            MediaCommand::SetLocalPreview { destination } => {
                self.camera.set_preview(destination);
                self.update_publications(&mut reports).await?;
            }
            MediaCommand::SetPlayback { target, playback } => {
                self.audio.playback(target, playback);
            }
            MediaCommand::SetAudioRoutes { revision, routes } => self.audio.route(revision, routes),
            MediaCommand::SetVideoSlotPlan { revision, slots } => {
                for slot in &slots {
                    if let Some(fence) = slot.fence {
                        super::record_seen_csrc(&mut self.seen_csrcs, fence.assignment_id);
                    }
                }
                self.video
                    .plan(&self.graph, self.codec, revision, slots)
                    .await?;
            }
            _ => return Err(MediaFatalError::Internal),
        }
        Ok(reports)
    }

    /// Opens, keeps or closes the microphone for the mute setting and the host's device choice.
    fn mic_capture(&mut self, reports: &mut Vec<MediaReportKind>) {
        self.mic.update(
            &self.graph,
            self.devices.as_ref(),
            self.settings.muted,
            reports,
        );
    }

    /// Whether `command` will open the call's microphone.
    fn opens_microphone(&self, command: &MediaCommand) -> bool {
        let unmuted = !self.settings.muted;
        !self.mic.is_open()
            && match command {
                MediaCommand::SetMuted { muted } => !muted,
                MediaCommand::StartNegotiation { .. } => unmuted,
                MediaCommand::DevicesChanged => unmuted && self.codec.is_some(),
                _ => false,
            }
    }

    /// Before the call opens its microphone: a Test microphone's own capture of it lets go
    /// first, as some devices can't be open twice. Tells the test the call's microphone is
    /// opening (the test then reads the call's line) and waits for it, `TEST_YIELD` at most.
    async fn yield_test_microphone(&self) {
        let Some(line) = &self.test_line else {
            return;
        };
        line.capture(true);
        let until = tokio::time::Instant::now() + TEST_YIELD;
        while line.test_holds_microphone() && tokio::time::Instant::now() < until {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
}
