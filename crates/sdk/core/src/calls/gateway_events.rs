//! Ordered once-only gateway voice event handlers for `SessionCalls`.
//! Enforces `peer_id` ownership, per-type route revisions and phase-aware error classification.

use crate::{Generation, Uuid};
use papo_api::gateway::{Command, Event, KnownEvent};
use std::sync::Arc;
use tokio::time::Instant;

use super::{
    coordinator::{CoordinatorState, JoinDispatchState, SessionCalls, SideEffects},
    errors::{VoiceErrorCode, VoiceErrorDisposition, classify_voice_error},
    fifo::QueuedVoiceCommand,
    media_port::MediaCommand,
    model::{CallEndReason, CallPhase, CallWarning},
};

impl SessionCalls {
    /// Processes one incoming gateway event in strict socket order straight from the receive path.
    pub(crate) fn on_gateway_event(
        self: &Arc<Self>,
        generation: Generation,
        event: &Event,
        runtime: &tokio::runtime::Handle,
    ) {
        let Event::Known(known) = event else {
            return;
        };
        let mut effects = SideEffects::default();
        {
            let mut guard = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.generation != generation {
                return;
            }
            match known {
                KnownEvent::PresenceSync(payload) => {
                    guard.reducer.apply_presence_sync(payload);
                    self.publish_rooms_locked(&mut guard);
                    self.publish_active_locked(&mut guard);
                }
                KnownEvent::VoiceJoined(payload) => {
                    self.handle_voice_joined_locked(&mut guard, payload, &mut effects);
                }
                KnownEvent::VoiceAnswer(payload) => {
                    self.handle_voice_answer_locked(&mut guard, payload, &mut effects);
                }
                KnownEvent::VoiceOffer(payload) => {
                    Self::handle_voice_offer_locked(&mut guard, payload, &mut effects);
                }
                KnownEvent::VoiceICECandidate(payload) => {
                    Self::handle_voice_ice_locked(&mut guard, payload, &mut effects);
                }
                KnownEvent::VoiceStateUpdate(payload) => {
                    self.handle_voice_state_update_locked(&mut guard, payload, &mut effects);
                }
                KnownEvent::VoiceLeave(payload) => {
                    self.handle_voice_leave_locked(&mut guard, payload, &mut effects);
                }
                KnownEvent::ActiveSpeakerUpdate(payload) => {
                    if let Some(channel) = guard.reducer.apply_active_speakers(payload) {
                        self.publish_rooms_locked(&mut guard);
                        if guard
                            .active
                            .as_ref()
                            .is_some_and(|active| active.channel == channel)
                        {
                            self.publish_active_locked(&mut guard);
                        }
                    }
                }
                KnownEvent::VoiceAudioRoutes(payload) => {
                    let state = &mut *guard;
                    let peer_ref = Self::active_peer_ref(state.active.as_ref());
                    if state
                        .reducer
                        .apply_audio_routes(peer_ref, payload)
                        .is_some()
                        && let Some(active) = state.active.as_mut()
                    {
                        active.subscriptions.note_routes(&state.reducer);
                        let (revision, routes) = active.audio_route_plan(&state.reducer);
                        Self::enqueue_media_locked(
                            state,
                            MediaCommand::SetAudioRoutes { revision, routes },
                            &mut effects,
                        );
                        self.publish_active_locked(state);
                    }
                }
                KnownEvent::VoiceVideoRoutes(payload) => {
                    let state = &mut *guard;
                    let peer_ref = Self::active_peer_ref(state.active.as_ref());
                    if state
                        .reducer
                        .apply_video_routes(peer_ref, payload)
                        .is_some()
                    {
                        if let Some(active) = state.active.as_mut() {
                            active.subscriptions.note_routes(&state.reducer);
                            let (revision, slots) = active.next_slot_plan(&state.reducer);
                            Self::enqueue_media_locked(
                                state,
                                MediaCommand::SetVideoSlotPlan { revision, slots },
                                &mut effects,
                            );
                        }
                        self.publish_active_locked(state);
                    }
                }
                KnownEvent::Error(payload) => {
                    self.handle_voice_error_locked(&mut guard, payload, &mut effects);
                }
                _ => return,
            }
        }
        self.execute_effects(effects, runtime);
    }

    /// Someone's microphone, camera or share changed: the rooms show it, and in the call's
    /// channel so do its subscriptions and, for this peer's own camera, the engine.
    fn handle_voice_state_update_locked(
        &self,
        guard: &mut CoordinatorState,
        payload: &papo_api::gateway::VoiceStateUpdateEvent,
        effects: &mut SideEffects,
    ) {
        let Some((channel, user)) = guard.reducer.apply_state_update(payload) else {
            return;
        };
        self.publish_rooms_locked(guard);
        let in_call = guard
            .active
            .as_ref()
            .is_some_and(|active| active.channel == channel);
        if !in_call {
            return;
        }
        if user == self.account.user() {
            Self::note_camera_announced_locked(guard, payload.camera_on, effects);
            Self::note_screen_announced_locked(guard, payload.screen_sharing, effects);
        }
        self.reconcile_subscriptions_locked(guard, effects);
        self.publish_active_locked(guard);
    }

    fn handle_voice_joined_locked(
        &self,
        guard: &mut CoordinatorState,
        payload: &papo_api::gateway::VoiceJoinedEvent,
        effects: &mut SideEffects,
    ) {
        let Ok(channel) = payload.channel_id.parse::<Uuid>() else {
            return;
        };
        if payload.peer_id.is_empty() {
            return;
        }
        if let Some(join) = guard
            .abandoned_joins
            .iter_mut()
            .find(|join| join.channel == channel && join.awaits_join_reply())
        {
            join.peer_id = Some(payload.peer_id.clone());
            return;
        }
        let Some(active_channel) = guard
            .active
            .as_ref()
            .filter(|active| active.join_state == JoinDispatchState::Transmitted)
            .map(|active| active.channel)
        else {
            return;
        };
        let Some(admission) = guard.reducer.apply_voice_joined(active_channel, payload) else {
            return;
        };
        // Direct replies to earlier commands precede this acknowledgement. Keep known
        // peers for delayed broadcasts, which can still arrive after the replacement.
        guard.abandoned_joins.retain_mut(|join| {
            join.awaiting_leave_reply = false;
            join.peer_id.is_some()
        });
        let mut initial_wire = Vec::new();
        if let Some(active) = guard.active.as_mut() {
            active.phase = CallPhase::Joined;
            active.join_state = JoinDispatchState::Acknowledged;
            active.peer_id = Some(admission.peer_id);
            active.video_codec = Some(admission.video_codec);
            if !active.settings.audio.mic_muted() {
                initial_wire.push(QueuedVoiceCommand {
                    generation: active.generation,
                    attempt: active.attempt,
                    command: Command::VoiceMute {
                        channel_id: active.channel.to_string(),
                        muted: false,
                    },
                    allow_after_end: false,
                });
            }
        }
        for item in initial_wire {
            if !self.enqueue_wire_locked(guard, item, effects) {
                self.publish_rooms_locked(guard);
                return;
            }
        }
        Self::enqueue_media_locked(
            guard,
            MediaCommand::StartNegotiation {
                video_codec: admission.video_codec,
            },
            effects,
        );
        self.publish_rooms_locked(guard);
        self.publish_active_locked(guard);
    }

    fn handle_voice_answer_locked(
        &self,
        guard: &mut CoordinatorState,
        payload: &papo_api::gateway::VoiceAnswerEvent,
        effects: &mut SideEffects,
    ) {
        let Some(peer) = Self::active_peer_ref(guard.active.as_ref()) else {
            return;
        };
        if payload.channel_id.parse::<Uuid>().ok() != Some(peer.channel)
            || payload.peer_id != peer.peer_id
        {
            return;
        }
        if let Some(active) = guard.active.as_mut() {
            active.subscriptions.mark_first_answer_received();
        }
        Self::enqueue_media_locked(
            guard,
            MediaCommand::RemoteAnswer {
                sdp: payload.sdp.clone(),
            },
            effects,
        );
        self.reconcile_subscriptions_locked(guard, effects);
    }

    fn handle_voice_offer_locked(
        guard: &mut CoordinatorState,
        payload: &papo_api::gateway::VoiceOfferEvent,
        effects: &mut SideEffects,
    ) {
        let Some(peer) = Self::active_peer_ref(guard.active.as_ref()) else {
            return;
        };
        if payload.channel_id.parse::<Uuid>().ok() != Some(peer.channel)
            || payload.peer_id != peer.peer_id
        {
            return;
        }
        Self::enqueue_media_locked(
            guard,
            MediaCommand::RemoteOffer {
                sdp: payload.sdp.clone(),
            },
            effects,
        );
    }

    fn handle_voice_ice_locked(
        guard: &mut CoordinatorState,
        payload: &papo_api::gateway::VoiceICECandidateEvent,
        effects: &mut SideEffects,
    ) {
        let Some(peer) = Self::active_peer_ref(guard.active.as_ref()) else {
            return;
        };
        if payload.channel_id.parse::<Uuid>().ok() != Some(peer.channel)
            || payload.peer_id != peer.peer_id
        {
            return;
        }
        Self::enqueue_media_locked(
            guard,
            MediaCommand::RemoteIceCandidate {
                candidate: payload.candidate.clone(),
                sdp_mid: payload.sdp_mid.clone(),
                sdp_mline_index: payload.sdp_mline_index,
            },
            effects,
        );
    }

    fn handle_voice_leave_locked(
        &self,
        guard: &mut CoordinatorState,
        payload: &papo_api::gateway::VoiceLeaveEvent,
        effects: &mut SideEffects,
    ) {
        let channel = payload.channel_id.parse::<Uuid>().ok();
        let user = payload.user_id.parse::<Uuid>().ok();
        let peer_ref = Self::active_peer_ref(guard.active.as_ref());
        if let Some(channel) = channel
            && user == Some(self.account.user())
            && !payload.peer_id.is_empty()
            && !peer_ref
                .as_ref()
                .is_some_and(|peer| peer.channel == channel && peer.peer_id == payload.peer_id)
        {
            // A delayed leave for a known peer must not retire an unacknowledged join
            // on the same channel. Without a known peer, the ordered self-leave can
            // complete an abandoned join whose acknowledgement never arrived.
            let known = guard.abandoned_joins.iter().position(|join| {
                join.channel == channel && join.peer_id.as_deref() == Some(payload.peer_id.as_str())
            });
            let leaving = known.or_else(|| {
                guard.abandoned_joins.iter().position(|join| {
                    join.channel == channel && join.awaiting_leave_reply && join.awaits_join_reply()
                })
            });
            if let Some(pos) = leaving {
                guard.abandoned_joins.remove(pos);
            }
        }
        let outcome = guard
            .reducer
            .apply_leave(self.account.user(), peer_ref, payload);
        if outcome.ended_active_call {
            self.finish_active_locked(guard, CallEndReason::ServerRemoved, false, effects);
        } else if let Some(user) = user
            && guard
                .active
                .as_ref()
                .is_some_and(|active| channel == Some(active.channel))
        {
            if let Some(active) = guard.active.as_mut() {
                active.subscriptions.note_member_left(user);
            }
            if outcome.routes.audio_changed
                && let Some(active) = guard.active.as_ref()
            {
                let (revision, routes) = active.audio_route_plan(&guard.reducer);
                Self::enqueue_media_locked(
                    guard,
                    MediaCommand::SetAudioRoutes { revision, routes },
                    effects,
                );
            }
            if outcome.routes.video_changed
                && let Some(active) = guard.active.as_mut()
            {
                let (revision, slots) = active.next_slot_plan(&guard.reducer);
                Self::enqueue_media_locked(
                    guard,
                    MediaCommand::SetVideoSlotPlan { revision, slots },
                    effects,
                );
            }
            self.reconcile_subscriptions_locked(guard, effects);
            self.publish_active_locked(guard);
        }
        if outcome.rooms_changed {
            self.publish_rooms_locked(guard);
        }
    }

    fn handle_voice_error_locked(
        &self,
        guard: &mut CoordinatorState,
        payload: &papo_api::gateway::ErrorEvent,
        effects: &mut SideEffects,
    ) {
        let Some(code) = payload.code.as_deref().and_then(VoiceErrorCode::from_wire) else {
            return;
        };
        let has_peer_scope = payload.peer_id.as_deref().is_some_and(|id| !id.is_empty());
        if let Some(peer_id) = payload.peer_id.as_deref().filter(|id| !id.is_empty()) {
            let Some(active_peer) = Self::active_peer_ref(guard.active.as_ref()) else {
                return;
            };
            if peer_id != active_peer.peer_id {
                return;
            }
        }

        let err_channel = match payload
            .channel_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .map(str::parse::<Uuid>)
        {
            Some(Ok(ch)) => Some(ch),
            Some(Err(_)) => return,
            None => None,
        };

        // The pinned backend sends join rejections without a channel or peer. A scoped
        // room closure applies to the channel even if a replacement join is still pending.
        let unscoped = !has_peer_scope && err_channel.is_none();
        let can_reject_join = matches!(
            code,
            VoiceErrorCode::Forbidden
                | VoiceErrorCode::RoomFull
                | VoiceErrorCode::AlreadyInRoom
                | VoiceErrorCode::RateLimited
                | VoiceErrorCode::RoomClosed
        );
        if unscoped && Self::consume_abandoned_error(guard, code, can_reject_join) {
            return;
        }

        if let Some(ch) = err_channel
            && guard
                .active
                .as_ref()
                .is_none_or(|active| active.channel != ch)
        {
            return;
        }

        let Some(active) = guard.active.as_mut() else {
            return;
        };
        if !active.phase.is_active() {
            return;
        }
        if unscoped
            && active.join_state != JoinDispatchState::Acknowledged
            && !(active.join_state == JoinDispatchState::Transmitted && can_reject_join)
        {
            return;
        }
        let joining = active.phase == CallPhase::Joining;
        match classify_voice_error(code, joining) {
            VoiceErrorDisposition::Fatal(reason) => {
                let send_leave = !joining
                    && !matches!(reason, CallEndReason::RoomClosed | CallEndReason::Forbidden);
                self.finish_active_locked(guard, reason, send_leave, effects);
            }
            VoiceErrorDisposition::NonFatal {
                warning,
                retry_subscriptions,
            } => {
                // `voice-room-full` after join rejects either a video or a screen-audio subscribe
                // without naming the kind. Only raise `VideoSlotsFull` when an unrouted video
                // subscription is actually pending.
                let warning = match warning {
                    Some(CallWarning::VideoSlotsFull)
                        if !active.subscriptions.has_unrouted_video(&guard.reducer) =>
                    {
                        None
                    }
                    other => other,
                };
                if let Some(warning) = warning {
                    active.push_warning(warning);
                }
                if retry_subscriptions {
                    active
                        .subscriptions
                        .note_retryable_rejection(&guard.reducer, Instant::now());
                    if let Some(at) = active.subscriptions.next_wakeup(
                        active.channel,
                        self.account.user(),
                        &guard.reducer,
                    ) {
                        Self::stage_subscription_wakeup_locked(active, at, effects);
                    }
                }
                self.publish_active_locked(guard);
            }
        }
    }

    fn consume_abandoned_error(
        guard: &mut CoordinatorState,
        code: VoiceErrorCode,
        can_reject_join: bool,
    ) -> bool {
        // Not-found can complete the leave of a join that never acquired a peer.
        if let Some(pos) = guard
            .abandoned_joins
            .iter()
            .position(|join| join.awaiting_leave_reply)
            && (code == VoiceErrorCode::NotFound
                || (!guard.abandoned_joins[pos].awaits_join_reply()
                    && code == VoiceErrorCode::RateLimited))
        {
            guard.abandoned_joins.remove(pos);
            return true;
        }
        if can_reject_join
            && let Some(join) = guard
                .abandoned_joins
                .iter_mut()
                .find(|join| join.awaits_join_reply())
        {
            join.join_rejected = true;
            return true;
        }
        false
    }
}
