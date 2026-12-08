//! Talkers over time: rings held between words, the recent talkers a pill shows, the order
//! people arrived in and when each last spoke.

use super::{
    super::{
        ActiveCallView, CallParticipantItem, CallParticipantKey, RoomParticipantItem, VoiceRoomView,
    },
    MAX_RECENT_TALKERS, RECENT_TALKER_WINDOW, Spoke, TALKING_RING_HOLD, Talkers,
};
use papo_sdk::{
    AccountId, CallAttemptId, CallPhase, CallSettings, CaptureState, Generation,
    MediaTransportState, ParticipantPlayback, ServerAddress, SpeakingState, Uuid, VoiceDeviceState,
};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

const ME: u128 = 1;

fn user(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// A call view where `talking` are selected and `muted` are muted (everyone else is quiet).
pub(in crate::calls) fn view(
    attempt: u64,
    people: &[u128],
    talking: &[u128],
    muted: &[u128],
) -> ActiveCallView {
    let server = ServerAddress::parse("https://talk.example").unwrap().id();
    let account = AccountId::new(server, user(ME));
    let attempt = CallAttemptId::from_raw(attempt);
    let participants = people
        .iter()
        .map(|&n| CallParticipantItem {
            key: CallParticipantKey {
                account,
                attempt,
                user: user(n),
            },
            user: user(n),
            username: None,
            nickname: None,
            avatar_format: None,
            device: Some(VoiceDeviceState {
                muted: muted.contains(&n),
                camera_on: false,
                screen_sharing: false,
                screen_audio: false,
            }),
            speaking: if talking.contains(&n) {
                SpeakingState::Selected
            } else {
                SpeakingState::NotSelected
            },
            playback: ParticipantPlayback::default(),
            video_tracks: Vec::new(),
        })
        .collect();
    ActiveCallView {
        version: 1,
        account,
        generation: Generation::for_test(1),
        attempt,
        channel: user(100),
        phase: CallPhase::Connected,
        video_codec: None,
        settings: CallSettings::default(),
        mic_capture: CaptureState::Inactive,
        mic_transmission: papo_sdk::MicTransmission::Off,
        camera_capture: CaptureState::Inactive,
        local_preview: None,
        transport: MediaTransportState::Connected,
        round_trip_ms: None,
        connection_quality: None,
        camera_transmission: None,
        screen_share: None,
        warnings: Vec::new(),
        participants,
        audio_routes_known: true,
        host_audio_focus: true,
    }
}

fn ids(ns: &[u128]) -> Vec<Uuid> {
    ns.iter().map(|&n| user(n)).collect()
}

#[test]
fn a_ring_holds_through_a_pause_between_words_and_then_goes() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe(&view(1, &[ME, 2], &[2], &[]), t0);
    assert!(talkers.ringed(t0).contains(&user(2)));

    // The server stops selecting them: the ring stays for the hold after they stopped,
    // then goes.
    let pause = t0 + Duration::from_millis(100);
    talkers.observe(&view(1, &[ME, 2], &[], &[]), pause);
    assert!(talkers.ringed(pause).contains(&user(2)));
    let hold_end = pause + TALKING_RING_HOLD;
    assert_eq!(talkers.next_change(pause), Some(hold_end));
    assert!(
        talkers
            .ringed(t0 + Duration::from_millis(399))
            .contains(&user(2))
    );
    assert!(!talkers.ringed(hold_end).contains(&user(2)));
}

#[test]
fn a_long_stretch_of_talking_without_new_views_keeps_its_full_hold_and_window() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe(&view(1, &[ME, 2], &[2], &[]), t0);
    // Identical views are coalesced: nothing arrives while they talk for ten seconds.
    let stopped = t0 + Duration::from_secs(10);
    assert!(talkers.ringed(stopped).contains(&user(2)));
    assert_eq!(talkers.next_change(stopped), None);
    talkers.observe(&view(1, &[ME, 2], &[], &[]), stopped);
    assert!(talkers.ringed(stopped).contains(&user(2)));
    assert_eq!(talkers.recent(stopped), ids(&[2]));
    assert_eq!(
        talkers.next_change(stopped),
        Some(stopped + TALKING_RING_HOLD)
    );
    let after_hold = stopped + TALKING_RING_HOLD;
    assert!(!talkers.ringed(after_hold).contains(&user(2)));
    assert_eq!(talkers.recent(after_hold), ids(&[2]));
    assert_eq!(
        talkers.next_change(after_hold),
        Some(stopped + RECENT_TALKER_WINDOW)
    );
    assert_eq!(
        talkers.recent(stopped + RECENT_TALKER_WINDOW),
        Vec::<Uuid>::new()
    );
}

#[test]
fn muting_ends_the_ring_at_once_but_they_still_spoke_recently() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe(&view(1, &[ME, 2], &[2], &[]), t0);
    let muted_at = t0 + Duration::from_millis(50);
    talkers.observe(&view(1, &[ME, 2], &[2], &[2]), muted_at);
    assert_eq!(talkers.ringed(muted_at), BTreeSet::new());
    assert_eq!(talkers.recent(muted_at), ids(&[2]));
}

#[test]
fn the_pill_shows_talkers_first_then_the_most_recent_never_you_at_most_three() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    // 5 spoke first, then 4, then 3 (each stops when the next starts); you talk too.
    for (offset, n) in [(0, 5), (1, 4), (2, 3)] {
        let at = t0 + Duration::from_secs(offset);
        talkers.observe(&view(1, &[ME, 2, 3, 4, 5], &[n], &[]), at);
    }
    let now = t0 + Duration::from_secs(3);
    talkers.observe(&view(1, &[ME, 2, 3, 4, 5], &[2, ME], &[]), now);
    let recent = talkers.recent(now);
    assert_eq!(recent.len(), MAX_RECENT_TALKERS);
    assert_eq!(recent, ids(&[2, 3, 4]));
    assert!(
        talkers.ringed(now).contains(&user(ME)),
        "your own ring still shows"
    );

    // After the window, those who went quiet leave the pill (4 stopped at t0 + 2 s);
    // talkers stay.
    let later = t0 + Duration::from_secs(2) + RECENT_TALKER_WINDOW;
    talkers.observe(&view(1, &[ME, 2, 3, 4, 5], &[2], &[]), later);
    assert_eq!(talkers.recent(later), ids(&[2, 3]));
}

#[test]
fn leaving_forgets_someone_and_a_new_attempt_starts_over() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe(&view(1, &[ME, 2, 3], &[2, 3], &[]), t0);
    talkers.observe(&view(1, &[ME, 3], &[], &[]), t0);
    assert_eq!(talkers.recent(t0), ids(&[3]));
    talkers.observe(&view(2, &[ME, 3], &[], &[]), t0);
    assert_eq!(talkers.recent(t0), Vec::<Uuid>::new());
    assert_eq!(talkers.next_change(t0), None);
}

/// A watched room on `channel` where `talking` are selected and `muted` are muted.
fn room(channel: u128, people: &[u128], talking: &[u128], muted: &[u128]) -> VoiceRoomView {
    VoiceRoomView {
        channel: user(channel),
        participants: people
            .iter()
            .map(|&n| RoomParticipantItem {
                user: user(n),
                username: None,
                nickname: None,
                avatar_format: None,
                device: Some(VoiceDeviceState {
                    muted: muted.contains(&n),
                    camera_on: false,
                    screen_sharing: false,
                    screen_audio: false,
                }),
                speaking: if talking.contains(&n) {
                    SpeakingState::Selected
                } else {
                    SpeakingState::NotSelected
                },
            })
            .collect(),
    }
}

#[test]
fn a_watched_room_s_ring_holds_through_a_pause_and_another_room_starts_over() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe_room(&room(100, &[2, 3], &[2], &[]), t0);
    assert_eq!(talkers.ringed(t0), BTreeSet::from([user(2)]));
    let pause = t0 + Duration::from_millis(50);
    talkers.observe_room(&room(100, &[2, 3], &[], &[]), pause);
    assert!(talkers.ringed(pause).contains(&user(2)));
    assert_eq!(talkers.next_change(pause), Some(pause + TALKING_RING_HOLD));
    assert_eq!(
        talkers.next_ring_change(pause),
        Some(pause + TALKING_RING_HOLD)
    );
    assert!(talkers.ringed(pause + TALKING_RING_HOLD).is_empty());
    // Once the ring went, only recency is left to change, which rings don't wait for.
    let after = pause + TALKING_RING_HOLD;
    assert_eq!(talkers.next_ring_change(after), None);
    assert_eq!(
        talkers.next_change(after),
        Some(pause + RECENT_TALKER_WINDOW)
    );
    // Nobody in a watched room is "you": all of them are recent talkers.
    assert_eq!(talkers.recent(pause), ids(&[2]));

    // Muting ends a ring at once, as in a call.
    talkers.observe_room(&room(100, &[2, 3], &[3], &[]), pause);
    talkers.observe_room(&room(100, &[2, 3], &[], &[3]), pause);
    assert!(!talkers.ringed(pause).contains(&user(3)));

    // Another room forgets this one's talk.
    talkers.observe_room(&room(200, &[2], &[], &[]), pause);
    assert!(talkers.ringed(pause).is_empty());
    assert_eq!(talkers.recent(pause), Vec::<Uuid>::new());
}

#[test]
fn people_arrive_after_those_already_there_who_go_in_id_order() {
    let t0 = Instant::now();
    let mut talkers = Talkers::new();
    talkers.observe_room(&room(100, &[7, 3, 5], &[], &[]), t0);
    talkers.observe_room(&room(100, &[3, 5, 7, 2], &[], &[]), t0);
    let order = |talkers: &Talkers, ns: &[u128]| -> Vec<Option<usize>> {
        ns.iter().map(|&n| talkers.arrival(user(n))).collect()
    };
    assert_eq!(
        order(&talkers, &[3, 5, 7, 2]),
        [Some(0), Some(1), Some(2), Some(3)],
        "those there first by ID, then the newcomer"
    );
    // Leaving and coming back puts them last; another room starts over.
    talkers.observe_room(&room(100, &[5, 7, 2], &[], &[]), t0);
    talkers.observe_room(&room(100, &[3, 5, 7, 2], &[], &[]), t0);
    assert_eq!(talkers.arrival(user(3)), Some(3));
    talkers.observe_room(&room(101, &[9, 3], &[], &[]), t0);
    assert_eq!(order(&talkers, &[3, 9, 5]), [Some(0), Some(1), None]);
}

#[test]
fn spoke_says_never_then_talking_since_its_start_then_when_they_stopped() {
    let t0 = Instant::now();
    let t1 = t0 + Duration::from_secs(1);
    let t2 = t0 + Duration::from_secs(2);
    let mut talkers = Talkers::new();
    talkers.observe(&view(1, &[ME, 2], &[], &[]), t0);
    assert_eq!(talkers.spoke(user(2)), Spoke::Never);
    talkers.observe(&view(1, &[ME, 2], &[2], &[]), t1);
    talkers.observe(&view(1, &[ME, 2], &[2], &[]), t2);
    assert_eq!(
        talkers.spoke(user(2)),
        Spoke::Talking(t1),
        "since it started"
    );
    talkers.observe(&view(1, &[ME, 2], &[], &[]), t2);
    assert_eq!(talkers.spoke(user(2)), Spoke::Stopped(t2));
    assert!(Spoke::Never < Spoke::Stopped(t0));
    assert!(Spoke::Stopped(t2) < Spoke::Talking(t0));
}
