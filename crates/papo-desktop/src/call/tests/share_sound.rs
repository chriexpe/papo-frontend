//! Whose shares' sound the call receives: every share that sends sound, earliest first, not
//! those muted for you, asked once per change and again for each new attempt.

use std::time::Instant;

use papo_sdk::{AudioTarget, CallAttemptId, CallPhase, LocalAudio, PlaybackSettings, Uuid};
use papo_sdk_ui::ClientCall;

use super::super::fixtures::{active, channel, me, user};
use super::super::{CallState, Control, Effect, Event};
use super::{effects, with_room};

/// A call of attempt `attempt` with `others`, of whom `sharing` share a screen with sound.
fn call(attempt: u64, others: &[u128], sharing: &[u128]) -> ClientCall {
    let mut call = active(
        me(),
        attempt,
        channel(1),
        CallPhase::Connected,
        LocalAudio::Live,
        others,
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
    call
}

/// The share-sound interest sent, if one was.
fn asked(sent: &[Effect]) -> Option<(CallAttemptId, Vec<Uuid>)> {
    sent.iter().find_map(|effect| match effect {
        Effect::Control {
            attempt,
            control: Control::ShareSound(publishers),
            ..
        } => Some((*attempt, publishers.clone())),
        _ => None,
    })
}

fn users(ids: &[u128]) -> Vec<Uuid> {
    ids.iter().map(|id| user(*id)).collect()
}

#[test]
fn every_share_with_sound_is_heard_earliest_first() {
    let t0 = Instant::now();
    let mut state: CallState = with_room(t0);
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[2, 3, 4], &[]))),
        t0,
    );
    assert_eq!(asked(&sent), None, "nobody shares: nothing to ask");
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[2, 3, 4], &[4]))),
        t0,
    );
    assert_eq!(
        asked(&sent),
        Some((CallAttemptId::from_raw(7), users(&[4])))
    );
    // A later share goes after, whatever the room's order.
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[2, 3, 4], &[2, 4]))),
        t0,
    );
    assert_eq!(asked(&sent).map(|(_, who)| who), Some(users(&[4, 2])));
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[2, 3, 4], &[2, 4]))),
        t0,
    );
    assert_eq!(asked(&sent), None, "unchanged: asked once");
    // The first one stops; the other keeps its place.
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[2, 3, 4], &[2]))),
        t0,
    );
    assert_eq!(asked(&sent).map(|(_, who)| who), Some(users(&[2])));
}

#[test]
fn a_share_muted_for_you_is_not_received_until_unmuted() {
    let t0 = Instant::now();
    let mut state: CallState = with_room(t0);
    effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[2, 3], &[2, 3]))),
        t0,
    );
    let sent = effects(
        &mut state,
        Event::VolumeSet {
            target: AudioTarget::screen(user(2)),
            playback: PlaybackSettings::new(100, true),
        },
        t0,
    );
    assert_eq!(asked(&sent).map(|(_, who)| who), Some(users(&[3])));
    // Their voice muted for you leaves their share alone.
    let sent = effects(
        &mut state,
        Event::VolumeSet {
            target: AudioTarget::microphone(user(3)),
            playback: PlaybackSettings::new(100, true),
        },
        t0,
    );
    assert_eq!(asked(&sent), None);
    let sent = effects(
        &mut state,
        Event::VolumeSet {
            target: AudioTarget::screen(user(2)),
            playback: PlaybackSettings::default(),
        },
        t0,
    );
    assert_eq!(asked(&sent).map(|(_, who)| who), Some(users(&[2, 3])));
}

#[test]
fn a_new_attempt_asks_again_and_your_own_share_never_counts() {
    let t0 = Instant::now();
    let mut state: CallState = with_room(t0);
    let mine = me().user().as_u128();
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(7, &[2], &[2, mine]))),
        t0,
    );
    assert_eq!(
        asked(&sent),
        Some((CallAttemptId::from_raw(7), users(&[2])))
    );
    let sent = effects(
        &mut state,
        Event::ClientPosted(Some(call(8, &[2], &[2]))),
        t0,
    );
    assert_eq!(
        asked(&sent),
        Some((CallAttemptId::from_raw(8), users(&[2])))
    );
}
