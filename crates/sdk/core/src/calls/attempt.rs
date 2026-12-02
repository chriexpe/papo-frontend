//! Active call attempt record, snapshot/slot-plan projection and deferred coordinator side effects.
//! Coordinator transitions and execution live in `coordinator.rs` and `lifecycle.rs`.

use crate::{AccountId, Generation, ResourceSnapshot, Uuid, observable::StateCell};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::{
    connection_quality::{ConnectionMetrics, QualityTracker},
    fifo::VoiceCommandSender,
    input::{MicGate, MicTransmission},
    media_port::{
        AudioRoute, CaptureState, MediaCommand, MediaLease, MediaTransportState, VideoDestination,
        VideoSlotBinding,
    },
    model::{
        AudioSource, AudioTarget, CallAttemptId, CallParticipant, CallPhase, CallSettings,
        CallSnapshot, CallWarning, ParticipantPlayback, PlaybackSettings, VideoBinding, VideoCodec,
        VideoKind, VideoTarget,
    },
    publishing::Publishing,
    push_to_talk::{PushToTalk, ReleaseDue},
    reducer::{ReducedVideoRoute, VoiceReducer},
    screen::ScreenShareState,
    screen_share::ScreenSource,
    subscriptions::SubscriptionPlanner,
    transmission::{CameraTransmission, SendAdaptation},
};

/// Explicit wire lifecycle of this attempt's `voice_join` command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JoinDispatchState {
    /// `voice_join` has not yet been enqueued (`Preparing`).
    NotQueued,
    /// `voice_join` is queued in the voice FIFO but has not yet been approved for wire send.
    Queued,
    /// `voice_join` was approved for wire transmission by `AccountSocket`, awaiting `voice_joined`.
    Transmitted,
    /// `voice_joined` was received and accepted for this attempt.
    Acknowledged,
}

/// A locally ended join with an outstanding server-side leave.
pub(crate) struct AbandonedJoin {
    pub attempt: CallAttemptId,
    pub channel: Uuid,
    /// A rejected join can still produce a separate error for its ordered leave.
    pub join_rejected: bool,
    /// Known peer identity, including acknowledgements received after the attempt ended.
    pub peer_id: Option<String>,
    /// The writer approved the leave and no later join has been acknowledged.
    pub awaiting_leave_reply: bool,
}

impl AbandonedJoin {
    pub(crate) fn awaits_join_reply(&self) -> bool {
        !self.join_rejected && self.peer_id.is_none()
    }
}

/// Active attempt owned by a session.
pub(crate) struct ActiveAttempt {
    pub attempt: CallAttemptId,
    pub generation: Generation,
    pub channel: Uuid,
    pub phase: CallPhase,
    pub peer_id: Option<String>,
    pub video_codec: Option<VideoCodec>,
    pub settings: CallSettings,
    pub mic_capture: CaptureState,
    pub camera_capture: CaptureState,
    pub transport: MediaTransportState,
    pub round_trip_ms: Option<u32>,
    /// The last window's measurements and the quality across windows, for this connection.
    pub connection_metrics: Option<ConnectionMetrics>,
    pub quality: QualityTracker,
    pub send_adaptation: Option<SendAdaptation>,
    pub camera_transmission: Option<CameraTransmission>,
    pub warnings: Vec<CallWarning>,
    /// Who holds push to talk now, and its release delay (`push_to_talk.rs`).
    pub push_to_talk: PushToTalk,
    /// The gate as last computed: what the engine was told, or starts from (`mic_gate.rs`).
    pub mic_gate: MicGate,
    pub playback: BTreeMap<AudioTarget, PlaybackSettings>,
    pub destinations: BTreeMap<(Uuid, VideoKind), Arc<dyn VideoDestination>>,
    /// The latest camera request (`MediaCommand::SetCamera`), `0` for the initial settings.
    pub camera_request: u64,
    /// The host destination showing the local camera, while one is bound.
    pub local_preview: Option<Arc<dyn VideoDestination>>,
    /// The server's `camera_on` for this peer as last told to the engine
    /// (`MediaCommand::CameraAnnounced`).
    pub camera_announced: bool,
    /// The screen the person shares, and what the server said of it (`screen.rs`).
    pub screen: ScreenShareState,
    /// What the server has heard this peer publishes (`voice_camera`, `screen_share_start`),
    /// told ahead of each offer that changes it.
    pub heard: Publishing,
    pub subscriptions: SubscriptionPlanner,
    pub scheduled_wakeup: Option<Instant>,
    pub video_slot_plan_revision: u64,
    pub pending_media_commands: VecDeque<MediaCommand>,
    pub media_lease: Option<Arc<dyn MediaLease>>,
    pub media_start_in_flight: bool,
    pub join_state: JoinDispatchState,
    pub host_audio_focus: bool,
    pub cancel: CancellationToken,
    pub snapshot_cell: Arc<StateCell<CallSnapshot>>,
    pub version: u64,
}

impl ActiveAttempt {
    /// Constructs a new `Preparing` attempt and its initial `StateCell`.
    pub(crate) fn new(
        account: AccountId,
        generation: Generation,
        attempt: CallAttemptId,
        channel: Uuid,
        settings: CallSettings,
        cancel: CancellationToken,
    ) -> (Self, Arc<StateCell<CallSnapshot>>) {
        let settings = CallSettings {
            input: settings.input.clamped(),
            ..settings
        };
        let initial = CallSnapshot {
            version: 1,
            account,
            generation,
            attempt,
            channel,
            phase: CallPhase::Preparing,
            peer_id: None,
            video_codec: None,
            settings,
            mic_capture: CaptureState::Inactive,
            camera_capture: CaptureState::Inactive,
            local_preview: None,
            transport: MediaTransportState::New,
            round_trip_ms: None,
            connection_metrics: None,
            connection_quality: None,
            send_adaptation: None,
            camera_transmission: None,
            screen_share: None,
            warnings: Vec::new(),
            mic_transmission: MicTransmission::Off,
            playback: BTreeMap::new(),
            participants: Vec::new(),
            audio_routes_known: false,
            audio_routes: BTreeMap::new(),
            video_bindings: Vec::new(),
            host_audio_focus: true,
        };
        let cell = StateCell::new(initial);
        let mut active = Self {
            attempt,
            generation,
            channel,
            phase: CallPhase::Preparing,
            peer_id: None,
            video_codec: None,
            settings,
            mic_capture: CaptureState::Inactive,
            camera_capture: CaptureState::Inactive,
            transport: MediaTransportState::New,
            round_trip_ms: None,
            connection_metrics: None,
            quality: QualityTracker::default(),
            send_adaptation: None,
            camera_transmission: None,
            warnings: Vec::new(),
            push_to_talk: PushToTalk::default(),
            mic_gate: MicGate::OPEN,
            playback: BTreeMap::new(),
            destinations: BTreeMap::new(),
            camera_request: 0,
            local_preview: None,
            camera_announced: false,
            screen: ScreenShareState::default(),
            heard: Publishing::default(),
            subscriptions: SubscriptionPlanner::default(),
            scheduled_wakeup: None,
            video_slot_plan_revision: 0,
            pending_media_commands: VecDeque::new(),
            media_lease: None,
            media_start_in_flight: false,
            join_state: JoinDispatchState::NotQueued,
            host_audio_focus: true,
            cancel,
            snapshot_cell: Arc::clone(&cell),
            version: 1,
        };
        // Push to talk starts closed: nothing is held yet.
        active.mic_gate = super::mic_gate::gate_of(&active);
        (active, cell)
    }

    /// Local playback settings for `user`, per source (defaults where none were set).
    fn participant_playback(&self, user: Uuid) -> ParticipantPlayback {
        let get = |source| {
            self.playback
                .get(&AudioTarget { user, source })
                .copied()
                .unwrap_or_default()
        };
        ParticipantPlayback {
            microphone: get(AudioSource::Microphone),
            screen: get(AudioSource::Screen),
        }
    }

    /// Projects the current `CallSnapshot` for this attempt.
    pub(crate) fn snapshot(&self, account: AccountId, reducer: &VoiceReducer) -> CallSnapshot {
        let participants = reducer
            .room_members(self.channel)
            .into_iter()
            .map(|(user, device, speaking)| CallParticipant {
                account,
                attempt: self.attempt,
                user,
                device,
                speaking,
                playback: self.participant_playback(user),
            })
            .collect();
        let video_bindings = reducer
            .video_routes()
            .values()
            .map(|route| VideoBinding {
                track_id: route.track_id.clone(),
                participant: route.participant,
                kind: route.kind,
                first_seq: route.first_seq,
                destination_id: self.visible_video_destination(route).map(|dest| dest.id()),
            })
            .collect();
        CallSnapshot {
            version: self.version,
            account,
            generation: self.generation,
            attempt: self.attempt,
            channel: self.channel,
            phase: self.phase,
            peer_id: self.peer_id.clone(),
            video_codec: self.video_codec,
            settings: self.settings,
            mic_capture: self.mic_capture,
            camera_capture: self.camera_capture,
            local_preview: self
                .local_preview
                .as_ref()
                .map(|destination| destination.id()),
            transport: self.transport,
            round_trip_ms: self.round_trip_ms,
            connection_metrics: self.connection_metrics,
            connection_quality: self.quality.quality(),
            send_adaptation: self.send_adaptation,
            camera_transmission: self.camera_transmission,
            screen_share: self.screen.transmission(),
            warnings: self.warnings.clone(),
            mic_transmission: super::mic_gate::transmission_of(self),
            playback: self.playback.clone(),
            participants,
            audio_routes_known: reducer.audio_routes_known(),
            audio_routes: reducer.audio_routes().clone(),
            video_bindings,
            host_audio_focus: self.host_audio_focus,
        }
    }

    fn visible_video_destination(
        &self,
        route: &ReducedVideoRoute,
    ) -> Option<&Arc<dyn VideoDestination>> {
        route.fence?;
        let target = VideoTarget {
            participant: route.participant,
            kind: route.kind,
        };
        if !self.subscriptions.is_interested(target) {
            return None;
        }
        self.destinations.get(&(target.participant, target.kind))
    }

    /// Advances the monotonic per-attempt slot-plan revision and projects `SetVideoSlotPlan`.
    pub(crate) fn next_slot_plan(
        &mut self,
        reducer: &VoiceReducer,
    ) -> (u64, Vec<VideoSlotBinding>) {
        self.video_slot_plan_revision = self.video_slot_plan_revision.saturating_add(1);
        let slots = reducer
            .video_routes()
            .values()
            .map(|route| VideoSlotBinding {
                track_id: route.track_id.clone(),
                participant: route.participant,
                kind: route.kind,
                fence: route.fence,
                destination: self.visible_video_destination(route).cloned(),
            })
            .collect();
        (self.video_slot_plan_revision, slots)
    }

    /// The audio routes the engine may play, for `MediaCommand::SetAudioRoutes`: every
    /// microphone route, and a share's sound only while this attempt asks for it. A screen-audio
    /// route the client no longer wants (or never asked for) is left out, so its slot stays
    /// silent in the engine until the SFU releases it.
    // Fail closed per publisher, not per subscription: a share withdrawn and asked again within
    // one round trip may, until the server's routes catch up, play its slot's previous share at
    // this one's settings (bounded by that round trip).
    pub(crate) fn audio_route_plan(&self, reducer: &VoiceReducer) -> (u64, Vec<AudioRoute>) {
        let heard = self.subscriptions.heard_screen_audio();
        let routes = reducer
            .audio_route_vec()
            .into_iter()
            .filter(|route| match route.source {
                AudioSource::Microphone => true,
                AudioSource::Screen => heard.contains(&route.user),
            })
            .collect();
        (reducer.audio_revision(), routes)
    }

    /// Appends `warning` if not already present.
    pub(crate) fn push_warning(&mut self, warning: CallWarning) {
        if !self.warnings.contains(&warning) {
            self.warnings.push(warning);
        }
    }

    /// Removes `warning` if present.
    pub(crate) fn clear_warning(&mut self, warning: CallWarning) {
        self.warnings.retain(|existing| *existing != warning);
    }
}

/// Side effects collected while holding `CoordinatorState` and executed after releasing the lock.
///
/// Wire commands are enqueued into the non-blocking voice FIFO under `CoordinatorState` in exact
/// state-mutation order; active-attempt media commands are queued into `ActiveAttempt::pending_media_commands`
/// and drained serially outside `CoordinatorState` under `SessionCalls::media_dispatch`.
#[derive(Default)]
pub(crate) struct SideEffects {
    pub drain_media: bool,
    pub stop_leases: Vec<(CallAttemptId, Arc<dyn MediaLease>)>,
    pub revoke_destinations: Vec<Arc<dyn VideoDestination>>,
    /// Shared screens the SDK let go of: dropped after the lock, where the host's release runs.
    pub release_screens: Vec<Arc<dyn ScreenSource>>,
    pub schedule_retry_at: Option<(CallAttemptId, Instant, CancellationToken)>,
    /// A push-to-talk release delay to wait out, fenced by its attempt and epoch.
    pub push_to_talk_release: Option<(CallAttemptId, ReleaseDue, CancellationToken)>,
}

/// Mutable state guarded by `SessionCalls::state`.
pub(crate) struct CoordinatorState {
    pub generation: Generation,
    pub online: bool,
    pub resources: Arc<ResourceSnapshot>,
    pub reducer: VoiceReducer,
    pub rooms_version: u64,
    pub active: Option<ActiveAttempt>,
    pub draining_attempts: BTreeSet<CallAttemptId>,
    pub abandoned_joins: VecDeque<AbandonedJoin>,
    pub command_sender: Option<(Generation, VoiceCommandSender)>,
}
