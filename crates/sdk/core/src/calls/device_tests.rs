//! Device changes, volumes and audio processing through the coordinator: what the media lease is
//! told, and how the engine's fallback reports become call warnings.

use super::{
    coordinator_tests::{FakeIceFetcher, Harness, id},
    fake_media::FakeStartBehavior,
    media_port::{CaptureState, MediaCommand, MediaReportKind, MediaWarning},
    model::{
        AudioDeviceKind, AudioProcessing, CallError, CallSettings, CallWarning, FallbackReason,
        LocalVolumes,
    },
};
use crate::ChannelKind;
use papo_api::gateway::{KnownEvent, VoiceJoinedEvent, VoiceState};

fn joined(h: &Harness, channel: crate::Uuid, me: crate::Uuid) {
    h.deliver(KnownEvent::VoiceJoined(Box::new(VoiceJoinedEvent {
        channel_id: channel.to_string(),
        peer_id: "p1".into(),
        video_codec: "vp8".into(),
        members: vec![VoiceState {
            user_id: me.to_string(),
            muted: true,
            ..Default::default()
        }],
        active_speakers: Vec::new(),
    })));
}

fn devices_changed_count(commands: &[MediaCommand]) -> usize {
    commands
        .iter()
        .filter(|command| matches!(command, MediaCommand::DevicesChanged))
        .count()
}

#[tokio::test(start_paused = true)]
async fn a_device_change_reaches_only_the_media_lease() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&h, c1, me);
    h.drain_sent_commands();
    let settings = call.snapshot().settings;

    call.devices_changed().unwrap();
    call.devices_changed().unwrap();

    assert_eq!(devices_changed_count(&lease.commands()), 2);
    assert!(h.drain_sent_commands().is_empty());
    assert_eq!(call.snapshot().settings, settings);

    call.leave();
    assert_eq!(call.devices_changed(), Err(CallError::Ended));
    assert_eq!(devices_changed_count(&lease.commands()), 2);
}

#[tokio::test(start_paused = true)]
async fn a_fallback_warning_says_why_and_lasts_while_the_default_stands_in() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&h, c1, me);
    let fallback = |device, reason| MediaReportKind::DeviceFallback { device, reason };
    let warnings = || call.snapshot().warnings;
    let mic = CallWarning::MicrophoneFellBack;
    let speaker = CallWarning::SpeakerFellBack;

    // The saved speaker was not there at join; the microphone then drops mid-call.
    lease.emit(fallback(
        AudioDeviceKind::Speaker,
        Some(FallbackReason::Unavailable),
    ));
    lease.emit(fallback(
        AudioDeviceKind::Microphone,
        Some(FallbackReason::Disconnected),
    ));
    tokio::task::yield_now().await;
    assert_eq!(
        warnings(),
        [
            speaker(FallbackReason::Unavailable),
            mic(FallbackReason::Disconnected)
        ]
    );

    // Back in use: only that device's warning goes.
    lease.emit(fallback(AudioDeviceKind::Microphone, None));
    tokio::task::yield_now().await;
    assert_eq!(warnings(), [speaker(FallbackReason::Unavailable)]);

    // The speaker arrives, is used, then drops: one warning, with the new reason.
    lease.emit(fallback(AudioDeviceKind::Speaker, None));
    lease.emit(fallback(
        AudioDeviceKind::Speaker,
        Some(FallbackReason::Disconnected),
    ));
    tokio::task::yield_now().await;
    assert_eq!(warnings(), [speaker(FallbackReason::Disconnected)]);

    // A reason change while it lasts replaces the warning instead of adding one.
    lease.emit(fallback(
        AudioDeviceKind::Speaker,
        Some(FallbackReason::Unavailable),
    ));
    lease.emit(fallback(AudioDeviceKind::Microphone, None));
    tokio::task::yield_now().await;
    assert_eq!(warnings(), [speaker(FallbackReason::Unavailable)]);

    lease.emit(fallback(AudioDeviceKind::Speaker, None));
    tokio::task::yield_now().await;
    assert_eq!(warnings(), Vec::<CallWarning>::new());
}

fn volume_commands(commands: &[MediaCommand]) -> Vec<LocalVolumes> {
    commands
        .iter()
        .filter_map(|command| match command {
            MediaCommand::SetVolumes { volumes } => Some(*volumes),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn volumes_join_with_the_call_and_change_only_locally() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let arriving = CallSettings {
        volumes: LocalVolumes::new(72, 100),
        ..CallSettings::default()
    };
    let call = h
        .join_arriving(c1, arriving, FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    assert_eq!(lease.settings.volumes, LocalVolumes::new(72, 100));
    joined(&h, c1, me);
    h.drain_sent_commands();

    call.set_output_volume(250).unwrap();
    call.set_input_volume(40).unwrap();
    // Unchanged: nothing to send.
    call.set_input_volume(40).unwrap();
    assert_eq!(
        volume_commands(&lease.commands()),
        [LocalVolumes::new(72, 200), LocalVolumes::new(40, 200)]
    );
    assert_eq!(call.snapshot().settings.volumes, LocalVolumes::new(40, 200));
    assert!(
        h.drain_sent_commands().is_empty(),
        "the server hears nothing"
    );

    call.leave();
    assert_eq!(call.set_input_volume(10), Err(CallError::Ended));
}

#[tokio::test(start_paused = true)]
async fn a_volume_changed_while_media_starts_reaches_the_lease() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let (open, gate) = tokio::sync::oneshot::channel();
    h.media.push_start(FakeStartBehavior::Gated(gate));
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    h.media.wait_starts(1).await;
    call.set_output_volume(60).unwrap();
    open.send(Ok(())).unwrap();
    let lease = h.media.wait_lease(1).await;
    lease.wait_commands(1).await;
    assert_eq!(lease.settings.volumes, LocalVolumes::default());
    assert_eq!(
        volume_commands(&lease.commands()),
        [LocalVolumes::new(100, 60)]
    );
}

fn processing_commands(commands: &[MediaCommand]) -> Vec<AudioProcessing> {
    commands
        .iter()
        .filter_map(|command| match command {
            MediaCommand::SetAudioProcessing { processing } => Some(*processing),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn processing_joins_with_the_call_and_changes_only_locally() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let without_echo = AudioProcessing {
        echo_cancellation: false,
        noise_suppression: true,
        ..AudioProcessing::default()
    };
    let arriving = CallSettings {
        processing: without_echo,
        ..CallSettings::default()
    };
    let call = h
        .join_arriving(c1, arriving, FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    assert_eq!(lease.settings.processing, without_echo);
    joined(&h, c1, me);
    h.drain_sent_commands();

    call.set_noise_suppression(false).unwrap();
    // Unchanged: nothing to send.
    call.set_noise_suppression(false).unwrap();
    call.set_echo_cancellation(true).unwrap();
    let echo_only = AudioProcessing {
        echo_cancellation: true,
        noise_suppression: false,
        ..AudioProcessing::default()
    };
    assert_eq!(
        processing_commands(&lease.commands()),
        [AudioProcessing::OFF, echo_only]
    );
    assert_eq!(call.snapshot().settings.processing, echo_only);
    assert!(
        h.drain_sent_commands().is_empty(),
        "the server hears nothing"
    );

    call.leave();
    assert_eq!(call.set_echo_cancellation(false), Err(CallError::Ended));
}

#[tokio::test(start_paused = true)]
async fn processing_changed_while_media_starts_reaches_the_lease() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let (open, gate) = tokio::sync::oneshot::channel();
    h.media.push_start(FakeStartBehavior::Gated(gate));
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    h.media.wait_starts(1).await;
    call.set_noise_suppression(false).unwrap();
    open.send(Ok(())).unwrap();
    let lease = h.media.wait_lease(1).await;
    lease.wait_commands(1).await;
    assert_eq!(lease.settings.processing, AudioProcessing::default());
    assert_eq!(
        processing_commands(&lease.commands()),
        [AudioProcessing {
            echo_cancellation: true,
            noise_suppression: false,
            ..AudioProcessing::default()
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn processing_that_fails_is_a_warning_for_the_rest_of_the_call() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&h, c1, me);
    lease.emit(MediaReportKind::Warning(
        MediaWarning::AudioProcessingUnavailable,
    ));
    lease.emit(MediaReportKind::MicCapture(CaptureState::Active));
    tokio::task::yield_now().await;
    let snapshot = call.snapshot();
    assert_eq!(snapshot.warnings, [CallWarning::AudioProcessingUnavailable]);
    assert_eq!(snapshot.mic_capture, CaptureState::Active);
}
