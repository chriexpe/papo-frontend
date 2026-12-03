//! A share's sound in the shell, headless: received as soon as someone shares with sound, from a
//! hidden window too, and set apart from the person's voice in their menu (Christian,
//! 2026-12-02). No SDK runs: the tests post the call views and read the commands sent.

use papo_sdk::{AudioTarget, CallPhase, LocalAudio, PlaybackSettings, Uuid};
use papo_sdk_ui::ClientCall;
use rune::Runtime;

use super::calls::{hangout, lumen, sent, with_room};
use super::navigation::click;
use super::{FRAME_S, Shell};
use crate::call::Control;
use crate::call::control::Command;
use crate::call::fixtures::{active, user};
use crate::call_card::card_person_key;
use crate::call_card::person_menu::{SCREEN_MUTE_KEY, SCREEN_VOLUME_KEY, VOLUME_KEY};

/// The call's attempt 7 on hangout with persons 2 and 3, `sharing` sharing a screen with sound.
fn post_sharing(rt: &mut Runtime<Shell>, sharing: &[u128]) {
    let mut call = active(
        lumen(),
        7,
        hangout(),
        CallPhase::Connected,
        LocalAudio::Live,
        &[2, 3],
        &[],
    );
    if let ClientCall::Active(view) = &mut call {
        for participant in &mut view.participants {
            if sharing.contains(&participant.user.as_u128())
                && let Some(device) = participant.device.as_mut()
            {
                device.screen_sharing = true;
                device.screen_audio = true;
            }
        }
    }
    rt.update(move |shell, tx| {
        shell.client_call_posted(Some(call), tx);
    });
    rt.frame(FRAME_S);
}

/// The share-sound interests sent.
fn share_sounds(commands: &[Command]) -> Vec<Vec<Uuid>> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::Control {
                control: Control::ShareSound(publishers),
                ..
            } => Some(publishers.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_share_is_heard_while_the_window_is_closed_to_the_tray() {
    let (mut rt, mut inbox) = with_room(&[2, 3], &[]);
    rt.update(|shell, _| shell.window_left());
    rt.frame(FRAME_S);
    post_sharing(&mut rt, &[2]);
    assert_eq!(share_sounds(&sent(&mut inbox)), [vec![user(2)]]);
    rt.update(|shell, tx| {
        shell.window_back(tx);
    });
    rt.frame(FRAME_S);
    assert_eq!(
        share_sounds(&sent(&mut inbox)),
        Vec::<Vec<Uuid>>::new(),
        "showing the window changes nothing heard"
    );
}

#[test]
fn someone_not_sharing_has_one_volume() {
    let (mut rt, _inbox) = with_room(&[2, 3], &[]);
    post_sharing(&mut rt, &[2]);
    click(&mut rt, "call-pill-body");
    click(&mut rt, &card_person_key(user(3)));
    assert!(rt.find(VOLUME_KEY).is_some());
    assert!(rt.find(SCREEN_VOLUME_KEY).is_none());
}

#[test]
fn a_sharer_s_menu_sets_their_share_s_sound_apart_from_their_voice() {
    let (mut rt, mut inbox) = with_room(&[2, 3], &[]);
    post_sharing(&mut rt, &[2]);
    sent(&mut inbox);
    click(&mut rt, "call-pill-body");
    click(&mut rt, &card_person_key(user(2)));
    assert!(rt.find(VOLUME_KEY).is_some(), "their menu");
    assert!(
        rt.find(SCREEN_VOLUME_KEY).is_some(),
        "with their share's sound"
    );

    click(&mut rt, SCREEN_MUTE_KEY);
    let commands = sent(&mut inbox);
    assert_eq!(
        share_sounds(&commands),
        [Vec::<Uuid>::new()],
        "no longer received"
    );
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::Control {
            control: Control::Playback { target, playback },
            ..
        } if *target == AudioTarget::screen(user(2)) && playback.muted
    )));
    assert_eq!(
        rt.state.call.volume(AudioTarget::microphone(user(2))),
        PlaybackSettings::default(),
        "their voice untouched"
    );
}
