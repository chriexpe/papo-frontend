//! Message playback and concurrent local players inside a real negotiated WebRTC call (D11 A2c
//! and §8): a `papo-call` lease negotiates SDP + ICE + DTLS/SRTP with an in-process `webrtcbin`
//! peer sending a 1300 Hz Opus voice track, while one or more local players (500 Hz video+audio
//! and 900 Hz audio) feed into the call's mixer through `LocalPlayback` ahead of `webrtcechoprobe`.

mod negotiated_peer;

use gstreamer as gst;
use negotiated_peer::{
    FAR_HZ, Host, NegotiatedCall, TonePlayer, assert_windows, wait_for_tone, webrtcdsp_here,
};
use papo_call::{LocalPlayback, PlaybackRoute};
use papo_sdk::{CaptureState, MediaCommand, MediaReportKind};
use std::{sync::Arc, time::Duration};

const VIDEO_PLAYER_HZ: f64 = 500.0;
const AUDIO_PLAYER_HZ: f64 = 900.0;

#[tokio::test]
async fn message_playback_plays_cleanly_through_a_negotiated_call_with_far_end_audio() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let local = LocalPlayback::new();
    let mut call = NegotiatedCall::start(&host, &local).await;

    // Wait for far-end negotiated Opus voice (1300 Hz) to reach the speaker.
    wait_for_tone(&host, FAR_HZ).await;

    // Start a local video+audio player (500 Hz) through the negotiated call's mixer.
    let player = TonePlayer::new(&local, VIDEO_PLAYER_HZ, true);
    player.set(gst::State::Playing);
    wait_for_tone(&host, VIDEO_PLAYER_HZ).await;

    // Both far-end voice and local playback heard continuously together.
    host.clear();
    tokio::time::sleep(Duration::from_millis(600)).await;
    let (samples, played, max_gap) = host.snapshot();
    assert!(played >= Duration::from_millis(500), "played {played:?}");
    assert!(
        max_gap <= Duration::from_millis(100),
        "echo-reference gap {max_gap:?}"
    );
    assert_windows(
        "negotiated + local",
        &samples,
        4,
        &[FAR_HZ, VIDEO_PLAYER_HZ],
        &[AUDIO_PLAYER_HZ],
    );

    // Call sound off silences far-end voice while leaving local playback untouched.
    call.lease
        .send(MediaCommand::SetSoundOff { off: true })
        .unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    host.clear();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (samples, _, _) = host.snapshot();
    assert_windows(
        "sound off",
        &samples,
        3,
        &[VIDEO_PLAYER_HZ],
        &[FAR_HZ, AUDIO_PLAYER_HZ],
    );

    // Sound back on and mic unmuted (live webrtcdsp against webrtcechoprobe): both streams
    // continue cleanly.
    call.lease
        .send(MediaCommand::SetSoundOff { off: false })
        .unwrap();
    call.lease
        .send(MediaCommand::SetMuted { muted: false })
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(report) = call.reports.recv().await {
            if matches!(
                report.kind,
                MediaReportKind::MicCapture(CaptureState::Active)
            ) {
                return;
            }
        }
    })
    .await
    .expect("mic opened with webrtcdsp");
    tokio::time::sleep(Duration::from_millis(250)).await;
    host.clear();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (samples, _, max_gap) = host.snapshot();
    assert!(
        max_gap <= Duration::from_millis(100),
        "echo-reference gap with live webrtcdsp: {max_gap:?}"
    );
    assert_windows(
        "sound on + live webrtcdsp",
        &samples,
        3,
        &[FAR_HZ, VIDEO_PLAYER_HZ],
        &[AUDIO_PLAYER_HZ],
    );

    drop(player);
    call.end().await;
    assert_eq!(local.route(), PlaybackRoute::OWN_DEVICE);
}

#[tokio::test]
async fn concurrent_video_and_audio_players_play_continuously_during_a_negotiated_call() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let local = LocalPlayback::new();
    let call = NegotiatedCall::start(&host, &local).await;
    wait_for_tone(&host, FAR_HZ).await;

    let video_player = TonePlayer::new(&local, VIDEO_PLAYER_HZ, true);
    let audio_player = TonePlayer::new(&local, AUDIO_PLAYER_HZ, false);
    video_player.set(gst::State::Playing);
    audio_player.set(gst::State::Playing);
    wait_for_tone(&host, VIDEO_PLAYER_HZ).await;
    wait_for_tone(&host, AUDIO_PLAYER_HZ).await;

    // All three streams (far-end 1300 Hz + video player 500 Hz + audio player 900 Hz) play
    // continuously together with zero gaps and bounded echo-reference cadence.
    host.clear();
    let cpu_before = process_cpu_ticks();
    tokio::time::sleep(Duration::from_millis(700)).await;
    let cpu_ticks = process_cpu_ticks().saturating_sub(cpu_before);
    let (samples, played, max_gap) = host.snapshot();
    assert!(played >= Duration::from_millis(600), "played {played:?}");
    assert!(
        max_gap <= Duration::from_millis(100),
        "echo-reference gap during concurrent playback: {max_gap:?}"
    );
    eprintln!(
        "concurrent playback (700 ms): played={played:?}, max_gap={max_gap:?}, cpu_ticks={cpu_ticks}"
    );
    assert_windows(
        "all three concurrent",
        &samples,
        5,
        &[FAR_HZ, VIDEO_PLAYER_HZ, AUDIO_PLAYER_HZ],
        &[],
    );

    // Pausing the audio player never interrupts the video player or far-end voice.
    audio_player.set(gst::State::Paused);
    tokio::time::sleep(Duration::from_millis(300)).await;
    host.clear();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (samples, played, max_gap) = host.snapshot();
    assert!(played >= Duration::from_millis(450), "played {played:?}");
    assert!(
        max_gap <= Duration::from_millis(100),
        "echo-reference gap after pause: {max_gap:?}"
    );
    assert_windows(
        "audio player paused",
        &samples,
        3,
        &[FAR_HZ, VIDEO_PLAYER_HZ],
        &[AUDIO_PLAYER_HZ],
    );

    // Resuming brings the audio player right back alongside the other two.
    audio_player.set(gst::State::Playing);
    wait_for_tone(&host, AUDIO_PLAYER_HZ).await;
    host.clear();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (samples, _, max_gap) = host.snapshot();
    assert!(
        max_gap <= Duration::from_millis(100),
        "echo-reference gap after resume: {max_gap:?}"
    );
    assert_windows(
        "audio player resumed",
        &samples,
        3,
        &[FAR_HZ, VIDEO_PLAYER_HZ, AUDIO_PLAYER_HZ],
        &[],
    );

    // Dropping one player leaves the other player and far-end voice unbroken.
    drop(audio_player);
    tokio::time::sleep(Duration::from_millis(250)).await;
    host.clear();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (samples, _, max_gap) = host.snapshot();
    assert!(
        max_gap <= Duration::from_millis(100),
        "echo-reference gap after close: {max_gap:?}"
    );
    assert_windows(
        "audio player closed",
        &samples,
        3,
        &[FAR_HZ, VIDEO_PLAYER_HZ],
        &[AUDIO_PLAYER_HZ],
    );

    drop(video_player);
    call.end().await;
    assert_eq!(local.route(), PlaybackRoute::OWN_DEVICE);
}

/// Process user + system CPU ticks from `/proc/self/stat` (10 ms per tick on Linux).
fn process_cpu_ticks() -> u64 {
    let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else {
        return 0;
    };
    let Some((_, rest)) = stat.rsplit_once(')') else {
        return 0;
    };
    let mut fields = rest.split_whitespace();
    let utime: u64 = fields.nth(11).and_then(|v| v.parse().ok()).unwrap_or(0);
    let stime: u64 = fields.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    utime + stime
}
