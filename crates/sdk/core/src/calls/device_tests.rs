//! Device changes through the coordinator: what the media lease is told, and how the engine's
//! fallback reports become call warnings.

use super::{
    coordinator_tests::{FakeIceFetcher, Harness, id},
    media_port::{MediaCommand, MediaReportKind},
    model::{AudioDeviceKind, CallError, CallSettings, CallWarning, FallbackReason},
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
