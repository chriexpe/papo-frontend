//! Observable call and voice-room projection joining admitted names, avatars and `connect_voice`.
//! Uses only `papo-sdk`'s public API; platform widgets, surfaces and copy belong to clients.

use futures_util::{Stream, StreamExt, stream};
use papo_sdk::{
    CallError, CallHandle, CallSettings, CallSnapshot, ConnectionState, ConnectionStatus,
    ResourceSnapshot, RoomsSnapshot, Session, Uuid,
};
use std::{collections::BTreeMap, pin::Pin, sync::Arc};

mod capability;
mod client_call;
mod slots;
mod spotlight;
mod talkers;
mod views;

pub use capability::VoiceCapability;
pub use client_call::{ClientCall, ClientCallService, ClientCallSubscription};
pub use slots::{
    CallSlots, Contender, Placed, SLOT_SWAP_HOLD, SlotKind, VOICE_SLOT_HOLD, VoiceHold, voice_hold,
};
pub use spotlight::{Spotlight, TileKey};
pub use talkers::{MAX_RECENT_TALKERS, RECENT_TALKER_WINDOW, Spoke, TALKING_RING_HOLD, Talkers};
pub use views::{
    ActiveCallView, CallParticipantItem, CallParticipantKey, CallView, ParticipantVideoBinding,
    RoomParticipantItem, VoiceRoomView,
};

/// Atomic baseline snapshot plus coalesced update stream closing on session revocation.
pub struct CallSubscription {
    /// Current view captured after subscribing to all source watches.
    pub snapshot: CallView,
    /// Subsequent views on call, room, resource or connection updates.
    pub stream: Pin<Box<dyn Stream<Item = CallView> + Send>>,
}

/// Observable call control and voice-room service bound to one account session.
#[derive(Clone)]
pub struct CallService {
    session: Session,
}

impl CallService {
    /// Binds to `session` without starting network requests or loading profiles.
    #[must_use]
    pub fn new(session: Session) -> Self {
        Self { session }
    }

    /// Joins `channel` on this session's socket with the chosen arrival `settings`, returning an
    /// attempt-scoped `CallHandle`.
    ///
    /// # Errors
    /// Returns typed precondition or lease failures from `Calls::join`.
    pub fn join(&self, channel: Uuid, settings: CallSettings) -> Result<CallHandle, CallError> {
        self.session.calls().join(channel, settings)
    }

    /// Reattaches to this session's active call handle after navigation or view rebuild.
    #[must_use]
    pub fn active(&self) -> Option<CallHandle> {
        self.session.calls().active()
    }

    /// Projects `connect_voice` for `channel` from the latest online admitted resource snapshot.
    ///
    /// Independent of `read_channel`; offline or incomplete evidence returns `Unknown`.
    #[must_use]
    pub fn connect_voice(&self, channel: Uuid) -> VoiceCapability {
        let status = *self.session.subscribe_connection().borrow();
        let resources = Arc::clone(&self.session.subscribe_resources().borrow());
        if self.session.is_closed()
            || status.state != ConnectionState::Online
            || status.generation != self.session.generation()
            || resources.generation != status.generation
        {
            return VoiceCapability::Unknown;
        }
        capability::capability(&resources, self.session.account().user(), channel)
    }

    /// Subscribes atomically to rooms and active call state joined with admitted user/profile data.
    #[must_use]
    pub fn subscribe(&self) -> CallSubscription {
        let calls = self.session.calls();
        let mut rooms_rx = calls.subscribe_rooms();
        let mut active_rx = calls.subscribe_active();
        let mut resources_rx = self.session.subscribe_resources();
        let mut connection_rx = self.session.subscribe_connection();

        let rooms = rooms_rx.borrow_and_update().clone();
        let active = active_rx.borrow_and_update().clone();
        let resources = Arc::clone(&resources_rx.borrow_and_update());
        let status = *connection_rx.borrow_and_update();
        let snapshot = project(&self.session, &rooms, active.as_ref(), &resources, status);

        let session = self.session.clone();
        let initial_last = snapshot.clone();
        let changes = stream::unfold(
            (
                rooms_rx,
                active_rx,
                resources_rx,
                connection_rx,
                session,
                initial_last,
            ),
            move |(
                mut rooms_rx,
                mut active_rx,
                mut resources_rx,
                mut connection_rx,
                session,
                mut last_view,
            )| async move {
                loop {
                    tokio::select! {
                        result = rooms_rx.changed() => result.ok()?,
                        result = active_rx.changed() => result.ok()?,
                        result = resources_rx.changed() => result.ok()?,
                        result = connection_rx.changed() => result.ok()?,
                    }
                    if session.is_closed() {
                        return None;
                    }
                    let rooms = rooms_rx.borrow_and_update().clone();
                    let active = active_rx.borrow_and_update().clone();
                    let resources = Arc::clone(&resources_rx.borrow_and_update());
                    let status = *connection_rx.borrow_and_update();
                    let view = project(&session, &rooms, active.as_ref(), &resources, status);
                    if view == last_view {
                        continue;
                    }
                    last_view = view.clone();
                    return Some((
                        view,
                        (
                            rooms_rx,
                            active_rx,
                            resources_rx,
                            connection_rx,
                            session,
                            last_view,
                        ),
                    ));
                }
            },
        );
        CallSubscription {
            snapshot,
            stream: Box::pin(changes.fuse()),
        }
    }
}

fn project(
    session: &Session,
    rooms: &RoomsSnapshot,
    active: Option<&CallSnapshot>,
    resources: &ResourceSnapshot,
    status: ConnectionStatus,
) -> CallView {
    let mut view = CallView {
        generation: status.generation,
        active: None,
        rooms: BTreeMap::new(),
        voice_access: BTreeMap::new(),
    };
    if session.is_closed()
        || status.state != ConnectionState::Online
        || session.generation() != status.generation
    {
        return view;
    }
    let matching_resources = resources.generation == status.generation;
    if matching_resources {
        view.voice_access = capability::voice_channels(resources, session.account().user());
    }
    if rooms.generation == status.generation {
        for (&channel, room) in &rooms.rooms {
            let participants = room
                .members
                .iter()
                .map(|member| {
                    let (username, nickname, avatar_format) =
                        user_identity(matching_resources, resources, member.user);
                    RoomParticipantItem {
                        user: member.user,
                        username,
                        nickname,
                        avatar_format,
                        device: member.device,
                        speaking: room.speaking_state(member.user, member.device),
                    }
                })
                .collect();
            view.rooms.insert(
                channel,
                VoiceRoomView {
                    channel,
                    participants,
                },
            );
        }
    }
    if let Some(call) = active
        && call.generation == status.generation
    {
        let participants = call
            .participants
            .iter()
            .map(|participant| {
                let (username, nickname, avatar_format) =
                    user_identity(matching_resources, resources, participant.user);
                let video_tracks = call
                    .video_bindings
                    .iter()
                    .filter(|binding| binding.participant == participant.user)
                    .map(|binding| ParticipantVideoBinding {
                        track_id: binding.track_id.clone(),
                        kind: binding.kind,
                        destination_id: binding.destination_id,
                    })
                    .collect();
                CallParticipantItem {
                    key: CallParticipantKey {
                        account: participant.account,
                        attempt: participant.attempt,
                        user: participant.user,
                    },
                    user: participant.user,
                    username,
                    nickname,
                    avatar_format,
                    device: participant.device,
                    speaking: participant.speaking,
                    playback: participant.playback,
                    video_tracks,
                }
            })
            .collect();
        view.active = Some(active_view(call, participants));
    }
    view
}

/// The active call's view: `call`'s own state with its admitted `participants`.
fn active_view(call: &CallSnapshot, participants: Vec<CallParticipantItem>) -> ActiveCallView {
    ActiveCallView {
        version: call.version,
        account: call.account,
        generation: call.generation,
        attempt: call.attempt,
        channel: call.channel,
        phase: call.phase,
        video_codec: call.video_codec,
        settings: call.settings,
        mic_capture: call.mic_capture,
        mic_transmission: call.mic_transmission,
        camera_capture: call.camera_capture,
        local_preview: call.local_preview,
        transport: call.transport,
        round_trip_ms: call.round_trip_ms,
        connection_quality: call.connection_quality,
        camera_transmission: call.camera_transmission,
        screen_share: call.screen_share,
        warnings: call.warnings.clone(),
        participants,
        audio_routes_known: call.audio_routes_known,
        host_audio_focus: call.host_audio_focus,
    }
}

fn user_identity(
    matching_resources: bool,
    resources: &ResourceSnapshot,
    user: Uuid,
) -> (Option<String>, Option<String>, Option<String>) {
    if !matching_resources {
        return (None, None, None);
    }
    let summary = resources.users.get(user);
    let profile = resources.profiles.get(user);
    (
        summary.and_then(|u| u.username.clone()),
        summary.and_then(|u| u.nickname.clone()),
        profile.and_then(|p| p.avatar_format.clone()),
    )
}
