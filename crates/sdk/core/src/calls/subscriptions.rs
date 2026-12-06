//! Demand-driven subscriptions to the tracks a subscriber receives only on request: cameras,
//! screens and a share's sound, with bounded retry backoff under backend rate limits.
//!
//! Video and screen-audio interest are two separate inputs: one never changes the other, so a
//! picture that stops showing never silences a share. Both share one pacing, because the
//! backend rate-limits `track_subscribe` per connection whatever its kind, and one backoff,
//! because its rejections name no track. Never predicts SFU slot indices: the route events
//! (`voice_video_routes`, `voice_audio_routes`) own slot attribution.

use crate::Uuid;
use papo_api::gateway::{Command, TrackKind};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use tokio::time::Instant;

use super::{
    model::{AudioSource, VideoTarget},
    reducer::VoiceReducer,
};

/// Minimum interval between consecutive `track_subscribe` commands (5/s backend limit → 200 ms).
const SUBSCRIBE_MIN_INTERVAL: Duration = Duration::from_millis(200);
/// Base backoff after a non-fatal subscription rejection (`voice-not-found`, `voice-rate-limited`, `voice-room-full`).
const RETRY_BASE_DELAY: Duration = Duration::from_millis(250);
/// Cap on exponential retry backoff.
const RETRY_MAX_DELAY: Duration = Duration::from_secs(4);
/// Shares heard at once: the screen-audio receive lines a call offers after its eight microphone
/// lines (the backend's default `VOICE_SCREEN_AUDIO_SLOTS`, papo-call's `ReceiveSlots`). Asking
/// for more would only be refused as `voice-room-full`.
pub const SCREEN_AUDIO_SLOTS: usize = 2;

/// One track received only on request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Subscribed {
    /// A camera or a screen's picture.
    Video(VideoTarget),
    /// The sound of a publisher's screen share.
    ScreenAudio(Uuid),
}

impl Subscribed {
    const fn participant(self) -> Uuid {
        match self {
            Self::Video(target) => target.participant,
            Self::ScreenAudio(user) => user,
        }
    }

    const fn wire_kind(self) -> TrackKind {
        match self {
            Self::Video(target) => target.kind.to_api(),
            Self::ScreenAudio(_) => TrackKind::ScreenAudio,
        }
    }

    /// Whether its publisher sends it now; a stopped track's slot is already released by the SFU.
    fn is_published(self, channel: Uuid, reducer: &VoiceReducer) -> bool {
        match self {
            Self::Video(target) => reducer.is_publishing(channel, target.participant, target.kind),
            Self::ScreenAudio(user) => reducer.is_publishing_screen_audio(channel, user),
        }
    }
}

/// Tracks the client's interest, desired subscriptions and retry timers for one call attempt.
#[derive(Debug, Default)]
pub(crate) struct SubscriptionPlanner {
    /// Whether the first `voice_answer` has been received for this attempt.
    first_answer_received: bool,
    /// Ordered, deduplicated video interest (what the client shows).
    video_interest: Vec<VideoTarget>,
    /// Ordered, deduplicated screen-audio interest (whose shares the client wants to hear).
    screen_audio_interest: Vec<Uuid>,
    /// Tracks we have sent `track_subscribe` for (and not yet unsubscribed).
    requested: BTreeSet<Subscribed>,
    /// Per-track backoff deadlines after non-fatal rejections.
    retry_after: BTreeMap<Subscribed, (u32, Instant)>,
    /// Earliest time the next `track_subscribe` may be emitted under the 5/s rate limit.
    next_subscribe_at: Option<Instant>,
}

impl SubscriptionPlanner {
    /// Updates ordered video interest, preserving priority and deduplicating entries. Screen
    /// audio is untouched. Returns whether the set changed.
    pub(crate) fn set_video_interest(&mut self, targets: Vec<VideoTarget>) -> bool {
        let previous: BTreeSet<_> = self.video_interest.iter().copied().collect();
        let mut seen = BTreeSet::new();
        self.video_interest = targets
            .into_iter()
            .filter(|target| seen.insert(*target))
            .collect();
        self.retry_after.retain(|track, _| match track {
            Subscribed::Video(target) => seen.contains(target),
            Subscribed::ScreenAudio(_) => true,
        });
        previous != seen
    }

    /// Updates whose shares the client wants to hear, highest priority first, deduplicated.
    /// Video is untouched.
    pub(crate) fn set_screen_audio_interest(&mut self, publishers: Vec<Uuid>) {
        let mut seen = BTreeSet::new();
        self.screen_audio_interest = publishers
            .into_iter()
            .filter(|user| seen.insert(*user))
            .collect();
        self.retry_after.retain(|track, _| match track {
            Subscribed::Video(_) => true,
            Subscribed::ScreenAudio(user) => seen.contains(user),
        });
    }

    /// Whether the client currently wants this video, independent of wire state.
    pub(crate) fn is_interested(&self, target: VideoTarget) -> bool {
        self.video_interest.contains(&target)
    }

    /// The publishers whose share sound this attempt asked for and has not withdrawn: the only
    /// screen-audio routes the engine may play.
    pub(crate) fn heard_screen_audio(&self) -> BTreeSet<Uuid> {
        self.requested
            .iter()
            .filter_map(|track| match track {
                Subscribed::ScreenAudio(user) => Some(*user),
                Subscribed::Video(_) => None,
            })
            .collect()
    }

    /// Marks the first remote SDP answer received, unlocking `track_subscribe` commands.
    pub(crate) fn mark_first_answer_received(&mut self) {
        self.first_answer_received = true;
    }

    /// Clears backoff for every track currently confirmed by a route event.
    pub(crate) fn note_routes(&mut self, reducer: &VoiceReducer) {
        for track in routed(reducer) {
            self.retry_after.remove(&track);
        }
    }

    /// Whether any requested subscription awaiting a route is a video track (camera or screen).
    /// Used to avoid raising `CallWarning::VideoSlotsFull` when `voice-room-full` rejects only a
    /// screen-audio subscription.
    pub(crate) fn has_unrouted_video(&self, reducer: &VoiceReducer) -> bool {
        let routed = routed(reducer);
        self.requested
            .iter()
            .any(|track| matches!(track, Subscribed::Video(_)) && !routed.contains(track))
    }

    /// Schedules bounded backoff for outstanding unrouted subscriptions after a non-fatal error.
    pub(crate) fn note_retryable_rejection(&mut self, reducer: &VoiceReducer, now: Instant) {
        let routed = routed(reducer);
        let unrouted: Vec<Subscribed> = self
            .requested
            .iter()
            .copied()
            .filter(|track| !routed.contains(track))
            .collect();
        for track in unrouted {
            self.requested.remove(&track);
            let attempts = self
                .retry_after
                .get(&track)
                .map_or(0, |(count, _)| count.saturating_add(1));
            let shift = attempts.min(4);
            let delay = RETRY_BASE_DELAY
                .saturating_mul(1_u32 << shift)
                .min(RETRY_MAX_DELAY);
            self.retry_after.insert(track, (attempts, now + delay));
        }
    }

    /// Removes all tracking for a publisher who left the room (server already freed their slots).
    pub(crate) fn note_member_left(&mut self, user: Uuid) {
        self.requested.retain(|track| track.participant() != user);
        self.retry_after
            .retain(|track, _| track.participant() != user);
    }

    /// What should be subscribed now, in the order subscriptions are sent: shares' sound first
    /// (hearing comes before seeing, as a voice does), at most [`SCREEN_AUDIO_SLOTS`] of them in
    /// the client's order, then video in the client's order. Never this peer's own tracks, nor
    /// a track its publisher doesn't send.
    fn desired(&self, channel: Uuid, self_user: Uuid, reducer: &VoiceReducer) -> Vec<Subscribed> {
        let wanted = |track: &Subscribed| {
            track.participant() != self_user && track.is_published(channel, reducer)
        };
        let audio = self
            .screen_audio_interest
            .iter()
            .map(|user| Subscribed::ScreenAudio(*user))
            .filter(wanted)
            .take(SCREEN_AUDIO_SLOTS);
        let video = self
            .video_interest
            .iter()
            .map(|target| Subscribed::Video(*target))
            .filter(wanted);
        audio.chain(video).collect()
    }

    /// Computes immediate `track_unsubscribe` / `track_subscribe` commands to reconcile with
    /// the interest.
    pub(crate) fn reconcile(
        &mut self,
        channel: Uuid,
        self_user: Uuid,
        reducer: &VoiceReducer,
        now: Instant,
    ) -> Vec<Command> {
        if !self.first_answer_received {
            return Vec::new();
        }
        let channel_str = channel.to_string();
        let mut commands = Vec::new();

        let desired = self.desired(channel, self_user, reducer);
        let desired_set: BTreeSet<Subscribed> = desired.iter().copied().collect();

        // Unsubscribe anything we requested that is no longer wanted (only send wire unsubscribe
        // if the publisher is still publishing; stopped tracks are already released by the SFU).
        let stale: Vec<Subscribed> = self
            .requested
            .iter()
            .copied()
            .filter(|track| !desired_set.contains(track))
            .collect();
        for track in stale {
            self.requested.remove(&track);
            self.retry_after.remove(&track);
            if track.is_published(channel, reducer) {
                commands.push(Command::TrackUnsubscribe {
                    channel_id: channel_str.clone(),
                    publisher_id: track.participant().to_string(),
                    kind: track.wire_kind(),
                });
            }
        }

        // Subscribe to newly desired tracks respecting backoff and the 5/s subscribe rate limit.
        for track in desired {
            if self.requested.contains(&track) {
                continue;
            }
            if let Some(&(_, deadline)) = self.retry_after.get(&track)
                && now < deadline
            {
                continue;
            }
            if let Some(next_at) = self.next_subscribe_at
                && now < next_at
            {
                break;
            }
            self.requested.insert(track);
            self.next_subscribe_at = Some(now + SUBSCRIBE_MIN_INTERVAL);
            commands.push(Command::TrackSubscribe {
                channel_id: channel_str.clone(),
                publisher_id: track.participant().to_string(),
                kind: track.wire_kind(),
            });
        }
        commands
    }

    /// Returns the earliest monotonic wakeup needed for retry backoff or rate-limit pacing.
    #[must_use]
    pub(crate) fn next_wakeup(
        &self,
        channel: Uuid,
        self_user: Uuid,
        reducer: &VoiceReducer,
    ) -> Option<Instant> {
        if !self.first_answer_received {
            return None;
        }
        let mut earliest: Option<Instant> = None;
        for track in self.desired(channel, self_user, reducer) {
            if self.requested.contains(&track) {
                continue;
            }
            let track_ready = self.retry_after.get(&track).map(|&(_, at)| at);
            let candidate = match (track_ready, self.next_subscribe_at) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            if let Some(at) = candidate {
                earliest = Some(earliest.map_or(at, |cur| cur.min(at)));
            }
        }
        earliest
    }
}

/// Every track a route event currently names: video routes, and screen-audio routes (microphone
/// routes are never subscribed).
fn routed(reducer: &VoiceReducer) -> BTreeSet<Subscribed> {
    let video = reducer.video_routes().values().map(|route| {
        Subscribed::Video(VideoTarget {
            participant: route.participant,
            kind: route.kind,
        })
    });
    let audio = reducer
        .audio_routes()
        .values()
        .filter(|target| target.source == AudioSource::Screen)
        .map(|target| Subscribed::ScreenAudio(target.user));
    video.chain(audio).collect()
}
