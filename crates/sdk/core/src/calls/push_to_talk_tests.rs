//! Push to talk and the input mode through the coordinator, on the paused clock: what gate the
//! media lease is told and when, what clients are shown, and that nothing ever reopens a
//! microphone the person turned off or carries a hold into another device, mode or call. The
//! pure holds are tested in `push_to_talk.rs`.

use std::time::Duration;

use super::{
    coordinator_tests::{FakeIceFetcher, Harness, id},
    fake_media::FakeMediaLeaseHandle,
    handle::CallHandle,
    input::{InputMode, InputSettings, MicGate, MicTransmission, Sends},
    media_port::{CaptureState, MediaCommand, MediaReportKind},
    model::{AudioDeviceKind, CallError, CallSettings, FallbackReason, LocalAudio},
    push_to_talk::PushToTalkSource,
};
use crate::ChannelKind;
use papo_api::gateway::{KnownEvent, VoiceJoinedEvent, VoiceState};

const KEY: PushToTalkSource = PushToTalkSource::from_raw(1);
const GLOBAL: PushToTalkSource = PushToTalkSource::from_raw(2);
const CLOSED: MicGate = MicGate {
    open: false,
    sends: Sends::Everything,
};
const OPEN: MicGate = MicGate::OPEN;
/// Voice activity's default: speech only.
const SPEECH: MicGate = MicGate {
    open: true,
    sends: Sends::Speech,
};

fn push_to_talk(release_delay_ms: u16) -> InputSettings {
    InputSettings {
        mode: InputMode::PushToTalk,
        release_delay_ms,
        ..InputSettings::default()
    }
}

/// The gates the lease was told, in order, since it started.
fn gates(lease: &FakeMediaLeaseHandle) -> Vec<MicGate> {
    lease
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            MediaCommand::SetMicGate(gate) => Some(gate),
            _ => None,
        })
        .collect()
}

/// Lets queued reports and timers run.
async fn settle() {
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
}

/// A call joined with the microphone on and `input`, its capture open.
async fn live_call(
    h: &Harness,
    input: InputSettings,
) -> (CallHandle, std::sync::Arc<FakeMediaLeaseHandle>) {
    let (me, c1) = (id(10), id(30));
    let arriving = CallSettings {
        audio: LocalAudio::Live,
        input,
        ..CallSettings::default()
    };
    let call = h
        .join_arriving(c1, arriving, FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    h.deliver(KnownEvent::VoiceJoined(Box::new(VoiceJoinedEvent {
        channel_id: c1.to_string(),
        peer_id: "p1".into(),
        video_codec: "vp8".into(),
        members: vec![VoiceState {
            user_id: me.to_string(),
            ..Default::default()
        }],
        active_speakers: Vec::new(),
    })));
    lease.emit(MediaReportKind::MicCapture(CaptureState::Active));
    settle().await;
    (call, lease)
}

fn harness() -> Harness {
    Harness::new(
        id(10),
        id(20),
        vec![(id(30), ChannelKind::Voice, false, true)],
    )
}

#[tokio::test(start_paused = true)]
async fn a_call_in_push_to_talk_starts_closed_and_sends_only_while_held_and_the_delay_runs() {
    let h = harness();
    let (call, lease) = live_call(&h, push_to_talk(200)).await;
    assert_eq!(lease.settings.mic_gate, CLOSED, "the line starts closed");
    assert!(
        !lease.settings.muted,
        "the device opens: push to talk gates it"
    );
    assert_eq!(call.snapshot().mic_transmission, MicTransmission::Waiting);

    call.press_push_to_talk(KEY).unwrap();
    assert_eq!(gates(&lease), [OPEN]);
    assert_eq!(call.snapshot().mic_transmission, MicTransmission::Sending);

    call.release_push_to_talk(KEY).unwrap();
    assert_eq!(gates(&lease), [OPEN], "the delay keeps sending");
    tokio::time::sleep(Duration::from_millis(199)).await;
    settle().await;
    assert_eq!(gates(&lease), [OPEN]);
    tokio::time::sleep(Duration::from_millis(2)).await;
    settle().await;
    assert_eq!(gates(&lease), [OPEN, CLOSED]);
    assert_eq!(call.snapshot().mic_transmission, MicTransmission::Waiting);
    assert!(
        !lease
            .commands()
            .iter()
            .any(|command| matches!(command, MediaCommand::SetMuted { .. })),
        "push to talk never closes or reopens the device"
    );
}

#[tokio::test(start_paused = true)]
async fn key_repeats_and_duplicates_tell_and_publish_nothing() {
    let h = harness();
    let (call, lease) = live_call(&h, push_to_talk(0)).await;
    call.press_push_to_talk(KEY).unwrap();
    let version = call.snapshot().version;
    for _ in 0..30 {
        call.press_push_to_talk(KEY).unwrap();
    }
    assert_eq!(call.snapshot().version, version, "repeats publish nothing");
    call.release_push_to_talk(KEY).unwrap();
    call.release_push_to_talk(KEY).unwrap();
    call.release_push_to_talk(GLOBAL).unwrap();
    assert_eq!(gates(&lease), [OPEN, CLOSED], "no delay: closed at once");
}

#[tokio::test(start_paused = true)]
async fn pressing_again_within_the_delay_never_lets_the_old_delay_close_it() {
    let h = harness();
    let (call, lease) = live_call(&h, push_to_talk(300)).await;
    call.press_push_to_talk(KEY).unwrap();
    call.release_push_to_talk(KEY).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    call.press_push_to_talk(KEY).unwrap();
    // Past the first delay's end: still sending, the key is held.
    tokio::time::sleep(Duration::from_millis(400)).await;
    settle().await;
    assert_eq!(gates(&lease), [OPEN]);
    call.release_push_to_talk(KEY).unwrap();
    tokio::time::sleep(Duration::from_millis(301)).await;
    settle().await;
    assert_eq!(gates(&lease), [OPEN, CLOSED]);
}

#[tokio::test(start_paused = true)]
async fn a_lost_source_closes_at_once_and_a_stale_one_releases_nobody_else() {
    let h = harness();
    let (call, lease) = live_call(&h, push_to_talk(500)).await;
    call.press_push_to_talk(KEY).unwrap();
    call.press_push_to_talk(GLOBAL).unwrap();
    call.release_push_to_talk(KEY).unwrap();
    call.cancel_push_to_talk(KEY).unwrap();
    assert_eq!(gates(&lease), [OPEN], "the global shortcut still holds");
    call.cancel_push_to_talk(GLOBAL).unwrap();
    assert_eq!(gates(&lease), [OPEN, CLOSED], "cancelled: no delay");

    // A release delay ends at once when its own source is lost.
    call.press_push_to_talk(KEY).unwrap();
    call.release_push_to_talk(KEY).unwrap();
    call.cancel_push_to_talk(KEY).unwrap();
    assert_eq!(gates(&lease), [OPEN, CLOSED, OPEN, CLOSED]);
    tokio::time::sleep(Duration::from_millis(600)).await;
    settle().await;
    assert_eq!(
        gates(&lease).len(),
        4,
        "the cancelled delay ends nothing later"
    );
}

#[tokio::test(start_paused = true)]
async fn turning_the_microphone_or_the_sound_off_ends_the_hold_and_a_press_never_turns_it_on() {
    let h = harness();
    let (call, lease) = live_call(&h, push_to_talk(500)).await;
    call.press_push_to_talk(KEY).unwrap();
    call.set_muted(true).unwrap();
    assert_eq!(gates(&lease), [OPEN, CLOSED], "closed without the delay");
    assert_eq!(call.snapshot().mic_transmission, MicTransmission::Off);

    // Pressed while off: ignored, not remembered.
    call.press_push_to_talk(KEY).unwrap();
    assert_eq!(call.snapshot().settings.audio, LocalAudio::MicOff);
    call.set_muted(false).unwrap();
    assert_eq!(gates(&lease), [OPEN, CLOSED], "turned on, nothing sent");

    call.press_push_to_talk(KEY).unwrap();
    call.set_sound_off(true).unwrap();
    assert_eq!(gates(&lease), [OPEN, CLOSED, OPEN, CLOSED]);
    call.press_push_to_talk(KEY).unwrap();
    call.set_sound_off(false).unwrap();
    assert_eq!(call.snapshot().settings.audio, LocalAudio::Live);
    assert_eq!(
        gates(&lease).len(),
        4,
        "sound back on sends nothing until pressed"
    );
}

#[tokio::test(start_paused = true)]
async fn a_new_mode_ends_the_hold_and_voice_activity_ignores_presses() {
    let h = harness();
    let (call, lease) = live_call(&h, push_to_talk(500)).await;
    call.press_push_to_talk(KEY).unwrap();
    // Voice activity sends speech: the gate opens for the mode, not for the key.
    call.set_input(InputSettings::default()).unwrap();
    assert_eq!(gates(&lease), [OPEN, SPEECH]);
    call.press_push_to_talk(KEY).unwrap();
    call.set_input(push_to_talk(500)).unwrap();
    assert_eq!(
        gates(&lease),
        [OPEN, SPEECH, CLOSED],
        "the key held before isn't inherited"
    );

    call.press_push_to_talk(KEY).unwrap();
    call.set_input(push_to_talk(100)).unwrap();
    assert_eq!(
        gates(&lease),
        [OPEN, SPEECH, CLOSED, OPEN],
        "a new delay keeps the hold"
    );
    call.release_push_to_talk(KEY).unwrap();
    tokio::time::sleep(Duration::from_millis(101)).await;
    settle().await;
    assert_eq!(
        gates(&lease),
        [OPEN, SPEECH, CLOSED, OPEN, CLOSED],
        "with the new delay"
    );
}

#[tokio::test(start_paused = true)]
async fn voice_activity_sends_speech_or_sound_above_a_manual_mark() {
    let h = harness();
    let (call, lease) = live_call(&h, InputSettings::default()).await;
    assert_eq!(lease.settings.mic_gate, SPEECH);
    let manual = InputSettings {
        automatic_sensitivity: false,
        sensitivity_dbov: -40,
        ..InputSettings::default()
    };
    call.set_input(manual).unwrap();
    call.set_input(InputSettings::default()).unwrap();
    assert_eq!(
        gates(&lease),
        [
            MicGate {
                open: true,
                sends: Sends::LouderThan { dbov: -40 },
            },
            SPEECH
        ]
    );
    assert_eq!(call.snapshot().mic_transmission, MicTransmission::Sending);
}

#[tokio::test(start_paused = true)]
async fn a_capture_that_changes_or_falls_back_ends_the_hold() {
    let h = harness();
    let (call, lease) = live_call(&h, push_to_talk(500)).await;
    call.press_push_to_talk(KEY).unwrap();
    lease.emit(MediaReportKind::MicCapture(CaptureState::Unavailable));
    settle().await;
    assert_eq!(gates(&lease), [OPEN, CLOSED]);
    assert_eq!(call.snapshot().mic_transmission, MicTransmission::Off);
    lease.emit(MediaReportKind::MicCapture(CaptureState::Active));
    settle().await;
    assert_eq!(
        gates(&lease).len(),
        2,
        "the capture back sends nothing until pressed"
    );

    call.press_push_to_talk(KEY).unwrap();
    lease.emit(MediaReportKind::DeviceFallback {
        device: AudioDeviceKind::Microphone,
        reason: Some(FallbackReason::Disconnected),
    });
    settle().await;
    assert_eq!(gates(&lease), [OPEN, CLOSED, OPEN, CLOSED]);

    // The speaker falling back leaves the microphone's hold alone.
    call.press_push_to_talk(KEY).unwrap();
    lease.emit(MediaReportKind::DeviceFallback {
        device: AudioDeviceKind::Speaker,
        reason: Some(FallbackReason::Disconnected),
    });
    settle().await;
    assert_eq!(gates(&lease).len(), 5);
    assert_eq!(gates(&lease).last(), Some(&OPEN));

    // The host's device change: the microphone may be another one now.
    call.devices_changed().unwrap();
    assert_eq!(gates(&lease).last(), Some(&CLOSED));
}

#[tokio::test(start_paused = true)]
async fn a_new_call_never_inherits_the_hold_or_the_old_delay() {
    let h = harness();
    let (call, lease) = live_call(&h, push_to_talk(500)).await;
    call.press_push_to_talk(KEY).unwrap();
    call.release_push_to_talk(KEY).unwrap();
    call.leave();
    assert_eq!(call.press_push_to_talk(KEY), Err(CallError::Ended));
    assert_eq!(call.release_push_to_talk(KEY), Err(CallError::Ended));
    lease.emit(MediaReportKind::Drained);
    settle().await;

    let next = h
        .join_arriving(
            id(30),
            CallSettings {
                audio: LocalAudio::Live,
                input: push_to_talk(500),
                ..CallSettings::default()
            },
            FakeIceFetcher::immediate(),
        )
        .unwrap();
    let second = h.media.wait_lease(2).await;
    assert_eq!(second.settings.mic_gate, CLOSED);
    tokio::time::sleep(Duration::from_millis(600)).await;
    settle().await;
    assert_eq!(gates(&second), [], "the first call's delay touches nothing");
    // A release for the old call's key, now on the new call, holds nothing.
    next.release_push_to_talk(KEY).unwrap();
    assert_eq!(gates(&second), []);
}

#[tokio::test(start_paused = true)]
async fn a_hold_made_before_the_lease_exists_reaches_it_as_it_starts() {
    let h = harness();
    let call = h
        .join_arriving(
            id(30),
            CallSettings {
                audio: LocalAudio::Live,
                input: push_to_talk(0),
                ..CallSettings::default()
            },
            FakeIceFetcher::immediate(),
        )
        .unwrap();
    call.press_push_to_talk(KEY).unwrap();
    let lease = h.media.wait_lease(1).await;
    let told = std::iter::once(lease.settings.mic_gate)
        .chain(gates(&lease))
        .last();
    assert_eq!(told, Some(OPEN), "the engine ends up open as the hold says");
}

#[tokio::test(start_paused = true)]
async fn a_hold_made_while_the_capture_opens_survives_it_opening() {
    let h = harness();
    let call = h
        .join_arriving(
            id(30),
            CallSettings {
                audio: LocalAudio::Live,
                input: push_to_talk(0),
                ..CallSettings::default()
            },
            FakeIceFetcher::immediate(),
        )
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    call.press_push_to_talk(KEY).unwrap();
    lease.emit(MediaReportKind::MicCapture(CaptureState::Active));
    settle().await;
    assert_eq!(
        gates(&lease),
        [OPEN],
        "still held once the microphone opened"
    );
    assert_eq!(call.snapshot().mic_transmission, MicTransmission::Sending);
}

#[tokio::test(start_paused = true)]
async fn turning_the_microphone_off_closes_the_gate_at_once_in_voice_activity_too() {
    let h = harness();
    let (call, lease) = live_call(&h, InputSettings::default()).await;
    call.set_muted(true).unwrap();
    let commands = lease.commands();
    let gate = commands.iter().position(|command| {
        matches!(
            command,
            MediaCommand::SetMicGate(MicGate { open: false, .. })
        )
    });
    let mute = commands
        .iter()
        .position(|command| matches!(command, MediaCommand::SetMuted { muted: true }));
    assert!(
        gate.is_some() && gate < mute,
        "the gate closes ahead of the device: {commands:?}"
    );
    call.set_muted(false).unwrap();
    let speech_closed = MicGate {
        open: false,
        ..SPEECH
    };
    assert_eq!(gates(&lease), [speech_closed, SPEECH]);
}

#[tokio::test(start_paused = true)]
async fn settings_given_at_join_are_brought_into_range() {
    let h = harness();
    let wild = InputSettings {
        release_delay_ms: 60_000,
        sensitivity_dbov: 20,
        ..push_to_talk(0)
    };
    let (call, _lease) = live_call(&h, wild).await;
    let input = call.snapshot().settings.input;
    assert_eq!(input.release_delay_ms, super::input::MAX_RELEASE_DELAY_MS);
    assert_eq!(input.sensitivity_dbov, 0);
}
