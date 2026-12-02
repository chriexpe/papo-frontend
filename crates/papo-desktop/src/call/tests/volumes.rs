//! Each person's volume for you: applied to a call as it starts and as they arrive, fenced to
//! that call, and only until the call's own view says it plays so.

use std::collections::BTreeMap;
use std::time::Instant;

use papo_sdk::{AudioTarget, CallAttemptId, CallPhase, LocalAudio, PlaybackSettings};
use papo_sdk_ui::ClientCall;

use super::super::fixtures::{active, channel, me, user};
use super::super::{CallState, Control, Effect, Event};
use super::{effects, with_room};

fn quiet() -> PlaybackSettings {
    PlaybackSettings::new(40, false)
}

fn call(others: &[u128]) -> ClientCall {
    active(
        me(),
        7,
        channel(1),
        CallPhase::Connected,
        LocalAudio::Live,
        others,
        &[],
    )
}

fn playback_of(effect: &Effect) -> (u128, PlaybackSettings) {
    match effect {
        Effect::Control {
            account,
            attempt,
            control: Control::Playback { target, playback },
        } => {
            assert_eq!((*account, *attempt), (me(), CallAttemptId::from_raw(7)));
            assert_eq!(*target, AudioTarget::microphone(target.user));
            (target.user.as_u128(), *playback)
        }
        other => panic!("expected a playback control, got {other:?}"),
    }
}

#[test]
fn a_kept_volume_plays_from_the_call_s_start_and_when_they_arrive() {
    let t0 = Instant::now();
    let mut state: CallState = with_room(t0);
    state.remember_volumes(BTreeMap::from([(
        AudioTarget::microphone(user(3)),
        quiet(),
    )]));
    let sent = effects(&mut state, Event::ClientPosted(Some(call(&[2]))), t0);
    assert!(
        sent.iter()
            .all(|effect| !matches!(effect, Effect::Control { .. })),
        "nobody kept is here yet: {sent:?}"
    );
    let sent = effects(&mut state, Event::ClientPosted(Some(call(&[2, 3]))), t0);
    let playbacks: Vec<_> = sent.iter().map(playback_of).collect();
    assert_eq!(
        playbacks,
        [(3, quiet())],
        "3 arrived: their volume, nobody else's"
    );
    // Once the call plays them so, nothing more is sent.
    let mut playing = call(&[2, 3]);
    if let ClientCall::Active(view) = &mut playing {
        for participant in &mut view.participants {
            if participant.user == user(3) {
                participant.playback.microphone = quiet();
            }
        }
    }
    assert_eq!(
        effects(&mut state, Event::ClientPosted(Some(playing)), t0),
        []
    );
}

#[test]
fn setting_a_volume_plays_it_now_and_back_to_full_forgets_it() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.step(Event::ClientPosted(Some(call(&[2]))), t0);
    let muted = PlaybackSettings::new(100, true);
    let sent = effects(
        &mut state,
        Event::VolumeSet {
            target: AudioTarget::microphone(user(2)),
            playback: muted,
        },
        t0,
    );
    assert_eq!(
        sent.iter().map(playback_of).collect::<Vec<_>>(),
        [(2, muted)]
    );
    assert_eq!(state.volume(AudioTarget::microphone(user(2))), muted);
    state.step(
        Event::VolumeSet {
            target: AudioTarget::microphone(user(2)),
            playback: PlaybackSettings::default(),
        },
        t0,
    );
    assert_eq!(
        state.volumes(),
        &BTreeMap::new(),
        "full and unmuted is not kept"
    );
}

#[test]
fn your_own_volume_is_never_set() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.remember_volumes(BTreeMap::from([
        (AudioTarget::microphone(me().user()), quiet()),
        (AudioTarget::screen(me().user()), quiet()),
    ]));
    let sent = effects(&mut state, Event::ClientPosted(Some(call(&[2]))), t0);
    assert!(
        sent.iter()
            .all(|effect| !matches!(effect, Effect::Control { .. }))
    );
}

#[test]
fn a_share_s_volume_is_its_own_and_never_moves_the_voice() {
    let t0 = Instant::now();
    let mut state = with_room(t0);
    state.remember_volumes(BTreeMap::from([(AudioTarget::screen(user(3)), quiet())]));
    let sent = effects(&mut state, Event::ClientPosted(Some(call(&[2, 3]))), t0);
    let playbacks: Vec<_> = sent
        .iter()
        .filter_map(|effect| match effect {
            Effect::Control {
                control: Control::Playback { target, playback },
                ..
            } => Some((*target, *playback)),
            _ => None,
        })
        .collect();
    assert_eq!(playbacks, [(AudioTarget::screen(user(3)), quiet())]);
    assert_eq!(
        state.volume(AudioTarget::microphone(user(3))),
        PlaybackSettings::default()
    );
}
