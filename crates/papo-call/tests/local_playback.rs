//! Papo's own playback through a running call, without devices: a player pipeline plays a WAV
//! file whose every frame carries its own number into the sink the call hands out, and a
//! synchronised speaker records which frames the call played, and when. Mixed with the call's
//! silence and nothing else, the frames come out exactly as they went in. The call offers its
//! output only with an echo reference, so these need `webrtcdsp`.

mod counting_playback;

use counting_playback::{Host, Player, RATE, apart_ms, call, jumps, now, webrtcdsp_here};
use gst::prelude::*;
use gstreamer as gst;
use papo_call::{LocalPlayback, PlaybackRoute};
use papo_sdk::{InitialMediaSettings, LocalVolumes, MediaCommand};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

#[tokio::test]
async fn a_paused_player_never_holds_the_call_back_and_resumes_where_it_was() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let local = LocalPlayback::new();
    let call = call(&host, &local, InitialMediaSettings::default()).await;
    let player = Player::new(&local);
    player.set(gst::State::Playing);
    tokio::time::sleep(Duration::from_millis(600)).await;
    player.set(gst::State::Paused);
    let span = Duration::from_secs(1);
    let played = host.played_over(span).await;
    assert!(
        played > span * 9 / 10,
        "paused: played {played:?} of {span:?}"
    );
    player.set(gst::State::Playing);
    tokio::time::sleep(Duration::from_millis(600)).await;
    drop(player);
    let frames = host.frames();
    // Every frame once, in order: nothing lost or heard twice across the pause.
    assert_eq!(jumps(&frames), []);
    assert_eq!(frames.first(), Some(&0));
    assert!(frames.len() > 1_000 * 48, "heard {}", frames.len());
    call.end().await;
}

#[tokio::test]
async fn a_seek_moves_the_sound_once_with_nothing_heard_twice() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let local = LocalPlayback::new();
    let call = call(&host, &local, InitialMediaSettings::default()).await;
    let player = Player::new(&local);
    player.set(gst::State::Playing);
    tokio::time::sleep(Duration::from_millis(500)).await;
    player.seek(gst::ClockTime::from_seconds(2));
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(player);
    let jumps = jumps(&host.frames());
    assert_eq!(jumps.len(), 1, "jumps {jumps:?}");
    let (before, after) = jumps[0];
    assert!(before < 2 * RATE, "before the seek, up to {before}");
    assert_eq!(after, 2 * RATE);
    call.end().await;
}

#[tokio::test]
async fn the_player_s_sound_plays_with_its_frames() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let local = LocalPlayback::new();
    let call = call(&host, &local, InitialMediaSettings::default()).await;
    let player = Player::new(&local);
    player.set(gst::State::Playing);
    tokio::time::sleep(Duration::from_millis(800)).await;
    let apart_ms = apart_ms(&host, &player, gst::ClockTime::ZERO);
    assert!(apart_ms <= 15, "sound and frames {apart_ms} ms apart");
    drop(player);
    call.end().await;
}

#[tokio::test]
async fn a_stalled_player_s_sound_comes_back_with_its_frames() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let local = LocalPlayback::new();
    let call = call(&host, &local, InitialMediaSettings::default()).await;
    let player = Player::new(&local);
    // Its sound's thread stops for 200 ms (a slow read), its frames' doesn't.
    player.stall_sound_once(
        gst::ClockTime::from_mseconds(300),
        Duration::from_millis(200),
    );
    player.set(gst::State::Playing);
    tokio::time::sleep(Duration::from_millis(700)).await;
    let settled = now();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let apart_ms = apart_ms(&host, &player, settled);
    assert!(apart_ms <= 15, "after the stall, {apart_ms} ms apart");
    drop(player);
    call.end().await;
}

#[tokio::test]
async fn the_call_s_sound_off_and_volume_leave_the_player_s_sound_alone() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let local = LocalPlayback::new();
    let settings = InitialMediaSettings {
        sound_off: true,
        volumes: LocalVolumes {
            input_percent: 100,
            output_percent: 30,
        },
        ..InitialMediaSettings::default()
    };
    let call = call(&host, &local, settings).await;
    let player = Player::new(&local);
    player.set(gst::State::Playing);
    tokio::time::sleep(Duration::from_millis(400)).await;
    call.lease
        .send(MediaCommand::SetVolumes {
            volumes: LocalVolumes {
                input_percent: 100,
                output_percent: 0,
            },
        })
        .unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    // Exactly as the player played them: neither muted nor scaled by the call.
    {
        let heard = host.heard();
        assert!(
            heard.frames.len() > 600 * 48,
            "heard {}",
            heard.frames.len()
        );
        assert_eq!(jumps(&heard.frames), []);
    }
    // The player's own volume is still its own.
    player.volume.set_property("mute", true);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = host.frames().len();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(host.frames().len(), before, "muted by its player");
    drop(player);
    call.end().await;
}

#[tokio::test]
async fn playback_through_a_muted_call_never_opens_the_microphone() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let local = LocalPlayback::new();
    let call = call(&host, &local, InitialMediaSettings::default()).await;
    let player = Player::new(&local);
    player.set(gst::State::Playing);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!host.frames().is_empty());
    assert_eq!(host.microphones.load(Ordering::Relaxed), 0);
    drop(player);
    call.end().await;
}

#[tokio::test]
async fn players_hear_when_the_call_ends_and_play_on_meanwhile() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let local = LocalPlayback::new();
    let changes = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&changes);
    let _watch = local.watch(move || {
        seen.fetch_add(1, Ordering::Relaxed);
    });
    let call = call(&host, &local, InitialMediaSettings::default()).await;
    assert_eq!(changes.load(Ordering::Relaxed), 1);
    let player = Player::new(&local);
    player.set(gst::State::Playing);
    tokio::time::sleep(Duration::from_millis(300)).await;
    call.end().await;
    assert_eq!(changes.load(Ordering::Relaxed), 2);
    assert_eq!(local.route(), PlaybackRoute::OWN_DEVICE);
    assert!(local.call_sink().is_none());
    // Until it moves, the player plays on into nothing, never stopped by the call's end.
    let position = || player.pipeline.query_position::<gst::ClockTime>().unwrap();
    let ended_at = position();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(position() > ended_at + gst::ClockTime::from_mseconds(200));
    let (_, state, _) = player.pipeline.state(gst::ClockTime::ZERO);
    assert_eq!(state, gst::State::Playing);
}

#[tokio::test]
async fn a_stopping_call_is_silent_before_its_players_are_told_to_move() {
    if !webrtcdsp_here() {
        return;
    }
    let host = Arc::new(Host::default());
    let local = LocalPlayback::new();
    let call = call(&host, &local, InitialMediaSettings::default()).await;
    let told = Arc::new(std::sync::Mutex::new(None));
    let told_at = Arc::clone(&told);
    // Told on the call's own thread as it stops: holding it there stands for a network that is
    // slow to close, the call's graph still running.
    let _watch = local.watch(move || {
        told_at.lock().unwrap().get_or_insert_with(now);
        std::thread::sleep(Duration::from_millis(300));
    });
    let player = Player::new(&local);
    player.set(gst::State::Playing);
    tokio::time::sleep(Duration::from_millis(400)).await;
    call.end().await;
    let told = told.lock().unwrap().expect("players were told");
    // Nothing the call held played once the players could move to their own devices.
    let heard = host.heard().starts.clone();
    assert!(!heard.is_empty());
    assert!(
        heard.iter().all(|(at, _)| *at < told),
        "played after its players moved"
    );
    drop(player);
}
