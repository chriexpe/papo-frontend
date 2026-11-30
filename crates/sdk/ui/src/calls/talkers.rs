//! Who is talking, as people see it: the server's speaking set, held briefly so a ring never
//! flickers between words, and the recent talkers a call's pill shows.
//!
//! Pure and clock-injected: the client feeds each call view with the time it saw it, and asks
//! when the answer next changes to schedule its own redraw. No timers or tasks here. The
//! speaking set itself is the SDK's (`SpeakingState`); how a ring or a pill looks is the client's.

use super::ActiveCallView;
use papo_sdk::{CallAttemptId, SpeakingState, Uuid};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

/// How long a ring stays after the server stops selecting someone, so it never flickers
/// between words (`docs/design.md` §17.2).
pub const TALKING_RING_HOLD: Duration = Duration::from_millis(300);

/// How long someone who stopped talking stays among the recent talkers (§17.3).
pub const RECENT_TALKER_WINDOW: Duration = Duration::from_secs(8);

/// At most this many recent talkers are shown (§17.3).
pub const MAX_RECENT_TALKERS: usize = 3;

/// One person's talking, as tracked. Deadlines start when they stop: a long stretch of talking
/// with no new view still leaves its full hold and window afterwards.
#[derive(Clone, Copy, Debug)]
enum Talk {
    /// The server selects them now, and they are not muted.
    Talking,
    /// No longer selected since `stopped_at`.
    Quiet {
        /// The view in which they stopped (or muted).
        stopped_at: Instant,
        /// When their ring goes: the hold after stopping, or at once when they muted.
        ring_until: Instant,
    },
}

impl Talk {
    /// The state after a view in which they are `selected` (and not muted) or not.
    fn next(self, selected: bool, muted: bool, now: Instant) -> Self {
        match (self, selected) {
            (_, true) => Self::Talking,
            (Self::Talking, false) => Self::Quiet {
                stopped_at: now,
                ring_until: if muted { now } else { now + TALKING_RING_HOLD },
            },
            (
                Self::Quiet {
                    stopped_at,
                    ring_until,
                },
                false,
            ) => Self::Quiet {
                stopped_at,
                // Never a ring on a muted person: a hold still running ends now.
                ring_until: if muted {
                    ring_until.min(now)
                } else {
                    ring_until
                },
            },
        }
    }

    fn ringed(self, now: Instant) -> bool {
        match self {
            Self::Talking => true,
            Self::Quiet { ring_until, .. } => now < ring_until,
        }
    }

    fn recent(self, now: Instant) -> bool {
        match self {
            Self::Talking => true,
            Self::Quiet { stopped_at, .. } => now < stopped_at + RECENT_TALKER_WINDOW,
        }
    }
}

/// Speaking state over time for one call attempt.
#[derive(Clone, Debug, Default)]
pub struct Talkers {
    attempt: Option<CallAttemptId>,
    me: Option<Uuid>,
    talks: BTreeMap<Uuid, Talk>,
}

impl Talkers {
    /// Starts with nobody talking.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes in `view`, seen at `now`. A new attempt starts over. A muted person's ring ends at
    /// once; someone who left is forgotten.
    pub fn observe(&mut self, view: &ActiveCallView, now: Instant) {
        if self.attempt != Some(view.attempt) {
            self.attempt = Some(view.attempt);
            self.talks.clear();
        }
        self.me = Some(view.account.user());
        let present: BTreeSet<Uuid> = view.participants.iter().map(|p| p.user).collect();
        self.talks.retain(|user, _| present.contains(user));
        for participant in &view.participants {
            let muted = participant.device.is_some_and(|device| device.muted);
            let selected = participant.speaking == SpeakingState::Selected && !muted;
            match self.talks.get_mut(&participant.user) {
                Some(talk) => *talk = talk.next(selected, muted, now),
                None if selected => {
                    self.talks.insert(participant.user, Talk::Talking);
                }
                None => {}
            }
        }
    }

    /// Everyone whose ring shows at `now`, you included: talking, or within the hold.
    #[must_use]
    pub fn ringed(&self, now: Instant) -> BTreeSet<Uuid> {
        self.talks
            .iter()
            .filter(|(_, talk)| talk.ringed(now))
            .map(|(&user, _)| user)
            .collect()
    }

    /// The recent talkers a pill shows at `now`, never you: those ringed first, then those who
    /// stopped in the last [`RECENT_TALKER_WINDOW`], most recent first, at most
    /// [`MAX_RECENT_TALKERS`].
    #[must_use]
    pub fn recent(&self, now: Instant) -> Vec<Uuid> {
        let mut recent: Vec<(bool, Option<Instant>, Uuid)> = self
            .talks
            .iter()
            .filter(|(user, talk)| Some(**user) != self.me && talk.recent(now))
            .map(|(&user, talk)| {
                let stopped_at = match talk {
                    Talk::Talking => None,
                    Talk::Quiet { stopped_at, .. } => Some(*stopped_at),
                };
                (talk.ringed(now), stopped_at, user)
            })
            .collect();
        // Ringed first; then talking before quiet (`None` last here, so reversed), the most
        // recently stopped first; ties keep the user order, so the pill holds still.
        recent.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| match (a.1, b.1) {
                    (None, None) => std::cmp::Ordering::Equal,
                    (None, Some(_)) => std::cmp::Ordering::Less,
                    (Some(_), None) => std::cmp::Ordering::Greater,
                    (Some(a), Some(b)) => b.cmp(&a),
                })
                .then(a.2.cmp(&b.2))
        });
        recent
            .into_iter()
            .take(MAX_RECENT_TALKERS)
            .map(|(_, _, user)| user)
            .collect()
    }

    /// When `ringed` or `recent` next changes without a new view, if they will: the earliest
    /// ring hold or recent window still running after `now`.
    #[must_use]
    pub fn next_change(&self, now: Instant) -> Option<Instant> {
        self.talks
            .values()
            .flat_map(|talk| match *talk {
                Talk::Talking => [None, None],
                Talk::Quiet {
                    stopped_at,
                    ring_until,
                } => [Some(ring_until), Some(stopped_at + RECENT_TALKER_WINDOW)],
            })
            .flatten()
            .filter(|&at| at > now)
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{ActiveCallView, CallParticipantItem, CallParticipantKey},
        MAX_RECENT_TALKERS, RECENT_TALKER_WINDOW, TALKING_RING_HOLD, Talkers,
    };
    use papo_sdk::{
        AccountId, CallAttemptId, CallPhase, CallSettings, CaptureState, Generation,
        MediaTransportState, ParticipantPlayback, ServerAddress, SpeakingState, Uuid,
        VoiceDeviceState,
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
    fn view(attempt: u64, people: &[u128], talking: &[u128], muted: &[u128]) -> ActiveCallView {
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
            camera_capture: CaptureState::Inactive,
            transport: MediaTransportState::Connected,
            round_trip_ms: None,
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
}
