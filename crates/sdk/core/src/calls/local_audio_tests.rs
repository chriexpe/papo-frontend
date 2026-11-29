//! Join settings and the sound-off rule through the coordinator: what the server and the media
//! lease are told, and in which order. The pure transitions are tested in `local_audio.rs`.

use super::{
    coordinator_tests::{FakeIceFetcher, Harness, id},
    fake_media::FakeStartBehavior,
    media_port::{IceServerConfig, MediaCommand},
    model::{CallSettings, LocalAudio},
};
use crate::ChannelKind;
use papo_api::gateway::{Command, KnownEvent, VoiceJoinedEvent, VoiceState};

/// The microphone and sound commands a lease received, in order, as short labels.
fn audio_commands(commands: &[MediaCommand]) -> Vec<&'static str> {
    commands
        .iter()
        .filter_map(|command| match command {
            MediaCommand::SetMuted { muted: true } => Some("mic off"),
            MediaCommand::SetMuted { muted: false } => Some("mic on"),
            MediaCommand::SetSoundOff { off: true } => Some("sound off"),
            MediaCommand::SetSoundOff { off: false } => Some("sound on"),
            _ => None,
        })
        .collect()
}

/// The `voice_mute` values sent since the last call.
fn sent_mutes(h: &mut Harness) -> Vec<bool> {
    h.drain_sent_commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::VoiceMute { muted, .. } => Some(muted),
            _ => None,
        })
        .collect()
}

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

#[tokio::test(start_paused = true)]
async fn joining_with_the_chosen_microphone_and_camera_tells_media_and_then_the_server() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let arriving = CallSettings {
        audio: LocalAudio::Live,
        camera_on: true,
        ..CallSettings::default()
    };
    let call = h
        .join_arriving(c1, arriving, FakeIceFetcher::immediate())
        .unwrap();
    assert_eq!(call.snapshot().settings, arriving);
    assert!(matches!(
        h.next_sent_command().await,
        Command::VoiceJoin { .. }
    ));
    let lease = h.media.wait_lease(1).await;
    assert!(!lease.settings.muted);
    assert!(!lease.settings.sound_off);
    assert!(lease.settings.camera_on);

    // The server starts everyone muted with the camera off; voice_joined carries the choice over.
    joined(&h, c1, me);
    let sent = h.drain_sent_commands();
    assert!(matches!(
        sent.as_slice(),
        [
            Command::VoiceMute { muted: false, .. },
            Command::VoiceCamera { on: true, .. }
        ]
    ));
}

#[tokio::test(start_paused = true)]
async fn sound_off_takes_the_microphone_with_it_and_gives_it_back_as_it_was() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    assert!(matches!(
        h.next_sent_command().await,
        Command::VoiceJoin { .. }
    ));
    let lease = h.media.wait_lease(1).await;
    joined(&h, c1, me);
    h.drain_sent_commands();

    let mut seen = 0;
    let mut step = |expected_media: &[&str], expected_wire: &[bool], h: &mut Harness| {
        let commands = audio_commands(&lease.commands());
        assert_eq!(&commands[seen..], expected_media);
        seen = commands.len();
        assert_eq!(sent_mutes(h), expected_wire);
    };

    call.set_muted(false).unwrap();
    step(&["mic on"], &[false], &mut h);

    // Sound off from Live: the microphone goes first, the server hears it is muted.
    call.set_sound_off(true).unwrap();
    assert_eq!(
        call.snapshot().settings.audio,
        LocalAudio::SoundOff { mic_was_off: false }
    );
    step(&["mic off", "sound off"], &[true], &mut h);

    // Sound on: sound comes back before the microphone.
    call.set_sound_off(false).unwrap();
    assert_eq!(call.snapshot().settings.audio, LocalAudio::Live);
    step(&["sound on", "mic on"], &[false], &mut h);

    // From a muted microphone, sound off and on never touch the microphone or the server.
    call.set_muted(true).unwrap();
    step(&["mic off"], &[true], &mut h);
    call.set_sound_off(true).unwrap();
    step(&["sound off"], &[], &mut h);
    call.set_sound_off(false).unwrap();
    assert_eq!(call.snapshot().settings.audio, LocalAudio::MicOff);
    step(&["sound on"], &[], &mut h);

    // Turning the microphone on while sound is off brings both back.
    call.set_sound_off(true).unwrap();
    step(&["sound off"], &[], &mut h);
    call.set_muted(false).unwrap();
    assert_eq!(call.snapshot().settings.audio, LocalAudio::Live);
    step(&["sound on", "mic on"], &[false], &mut h);
}

#[tokio::test(start_paused = true)]
async fn losing_audio_focus_while_sound_is_off_keeps_the_microphone_off_afterwards() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let arriving = CallSettings {
        audio: LocalAudio::Live,
        ..CallSettings::default()
    };
    let call = h
        .join_arriving(c1, arriving, FakeIceFetcher::immediate())
        .unwrap();
    assert!(matches!(
        h.next_sent_command().await,
        Command::VoiceJoin { .. }
    ));
    h.media.wait_lease(1).await;
    joined(&h, c1, me);
    h.drain_sent_commands();

    call.set_sound_off(true).unwrap();
    call.on_audio_focus_lost().unwrap();
    assert_eq!(
        call.snapshot().settings.audio,
        LocalAudio::SoundOff { mic_was_off: true }
    );
    call.set_sound_off(false).unwrap();
    assert_eq!(call.snapshot().settings.audio, LocalAudio::MicOff);
    // Muted once for sound off; focus loss and sound on said nothing more to the server.
    assert_eq!(sent_mutes(&mut h), vec![true]);
}

#[tokio::test(start_paused = true)]
async fn sound_off_before_media_starts_reaches_the_lease_as_its_initial_settings() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let (ice, gate) = FakeIceFetcher::with_gate();
    let call = h
        .join_arriving(
            c1,
            CallSettings {
                audio: LocalAudio::Live,
                ..CallSettings::default()
            },
            ice,
        )
        .unwrap();
    call.set_sound_off(true).unwrap();
    gate.send(Ok(Vec::<IceServerConfig>::new())).unwrap();
    let lease = h.media.wait_lease(1).await;
    assert!(lease.settings.muted);
    assert!(lease.settings.sound_off);
    assert_eq!(audio_commands(&lease.commands()), Vec::<&str>::new());
}

/// Joins arriving live and returns once the lease exists but before `voice_joined`.
async fn live_call_joining(h: &mut Harness, channel: crate::Uuid) -> super::handle::CallHandle {
    let arriving = CallSettings {
        audio: LocalAudio::Live,
        ..CallSettings::default()
    };
    let call = h
        .join_arriving(channel, arriving, FakeIceFetcher::immediate())
        .unwrap();
    assert!(matches!(
        h.next_sent_command().await,
        Command::VoiceJoin { .. }
    ));
    call
}

#[tokio::test(start_paused = true)]
async fn sound_off_during_an_in_flight_media_start_reaches_the_lease_before_negotiation() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let (gate, gated) = tokio::sync::oneshot::channel();
    h.media.push_start(FakeStartBehavior::Gated(gated));
    let arriving = CallSettings {
        audio: LocalAudio::Live,
        ..CallSettings::default()
    };
    let call = h
        .join_arriving(c1, arriving, FakeIceFetcher::immediate())
        .unwrap();
    h.media.wait_starts(1).await;

    // The factory already took "live" as its initial settings; sound off arrives mid-start,
    // before `voice_join` (sent once media has started).
    call.set_sound_off(true).unwrap();
    gate.send(Ok(())).unwrap();
    assert!(matches!(
        h.next_sent_command().await,
        Command::VoiceJoin { .. }
    ));
    let lease = h.media.wait_lease(1).await;
    assert!(!lease.settings.muted);
    joined(&h, c1, me);

    let commands = lease.commands();
    let negotiation = commands
        .iter()
        .position(|command| matches!(command, MediaCommand::StartNegotiation { .. }))
        .unwrap();
    assert_eq!(
        audio_commands(&commands[..negotiation]),
        ["mic off", "sound off"]
    );
    // Muted when voice_joined arrived, so the server is never told the microphone is on.
    assert_eq!(sent_mutes(&mut h), Vec::<bool>::new());
}

#[tokio::test(start_paused = true)]
async fn sound_off_while_joining_is_never_undone_by_voice_joined() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = live_call_joining(&mut h, c1).await;
    let lease = h.media.wait_lease(1).await;

    call.set_sound_off(true).unwrap();
    assert_eq!(audio_commands(&lease.commands()), ["mic off", "sound off"]);
    joined(&h, c1, me);
    assert_eq!(sent_mutes(&mut h), Vec::<bool>::new());
}

#[tokio::test(start_paused = true)]
async fn muting_while_sound_is_off_sticks_and_repeating_sound_off_sends_nothing() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = live_call_joining(&mut h, c1).await;
    let lease = h.media.wait_lease(1).await;
    joined(&h, c1, me);
    assert_eq!(sent_mutes(&mut h), [false]);

    call.set_sound_off(true).unwrap();
    assert_eq!(sent_mutes(&mut h), [true]);
    let before = audio_commands(&lease.commands()).len();

    // The microphone control always speaks: muting again resends, and now sticks.
    call.set_muted(true).unwrap();
    assert_eq!(
        call.snapshot().settings.audio,
        LocalAudio::SoundOff { mic_was_off: true }
    );
    assert_eq!(sent_mutes(&mut h), [true]);
    assert_eq!(audio_commands(&lease.commands())[before..], ["mic off"]);

    // Sound off again is a repeat: nothing for the server, nothing for media.
    let before = audio_commands(&lease.commands()).len();
    call.set_sound_off(true).unwrap();
    assert_eq!(sent_mutes(&mut h), Vec::<bool>::new());
    assert_eq!(audio_commands(&lease.commands()).len(), before);

    call.set_sound_off(false).unwrap();
    assert_eq!(call.snapshot().settings.audio, LocalAudio::MicOff);
}
