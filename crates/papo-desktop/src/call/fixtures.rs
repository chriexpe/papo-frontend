//! Call views as the SDK posts them, built by hand for tests: no client, network or clock.

use std::collections::BTreeMap;

use papo_sdk::{
    AccountId, CallAttemptId, CallEndReason, CallEnding, CallPhase, CallSettings, CaptureState,
    Generation, LocalAudio, MediaTransportState, ParticipantPlayback, ServerAddress, ServerId,
    SpeakingState, Uuid, VoiceDeviceState,
};
use papo_sdk_ui::{
    ActiveCallView, CallParticipantItem, CallParticipantKey, CallView, ClientCall,
    RoomParticipantItem, VoiceCapability, VoiceRoomView,
};

/// The test server.
pub(crate) fn server() -> ServerId {
    ServerAddress::parse("https://papo.example.invalid")
        .unwrap()
        .id()
}

/// Person `n`.
pub(crate) fn user(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// Your account: person 1 on the test server.
pub(crate) fn me() -> AccountId {
    AccountId::new(server(), user(1))
}

/// Call channel `n`.
pub(crate) fn channel(n: u128) -> Uuid {
    Uuid::from_u128(1000 + n)
}

/// Someone in a room: `talking` and `muted` as said, named after their number.
pub(crate) fn member(n: u128, talking: bool, muted: bool) -> RoomParticipantItem {
    RoomParticipantItem {
        user: user(n),
        username: Some(format!("p{n}")),
        nickname: None,
        avatar_format: None,
        device: Some(device(muted)),
        speaking: speaking(talking),
    }
}

/// `account`'s view: `rooms` on their channels, every one of `access` with its capability.
pub(crate) fn account_view(
    rooms: &[(Uuid, Vec<RoomParticipantItem>)],
    access: &[(Uuid, VoiceCapability)],
) -> CallView {
    CallView {
        generation: Generation::for_test(1),
        active: None,
        rooms: rooms
            .iter()
            .map(|(channel, participants)| {
                (
                    *channel,
                    VoiceRoomView {
                        channel: *channel,
                        participants: participants.clone(),
                    },
                )
            })
            .collect::<BTreeMap<_, _>>(),
        voice_access: access.iter().copied().collect(),
    }
}

/// The client's call: attempt `attempt` of `account` on `channel`, in `phase`, with `audio`,
/// and `others` (person numbers; `talking` among them) beside you.
pub(crate) fn active(
    account: AccountId,
    attempt: u64,
    channel: Uuid,
    phase: CallPhase,
    audio: LocalAudio,
    others: &[u128],
    talking: &[u128],
) -> ClientCall {
    let attempt = CallAttemptId::from_raw(attempt);
    let people = others.iter().map(|&n| user(n)).chain([account.user()]);
    let participants = people
        .map(|person| CallParticipantItem {
            key: CallParticipantKey {
                account,
                attempt,
                user: person,
            },
            user: person,
            username: Some(format!("u{}", person.as_u128())),
            nickname: None,
            avatar_format: None,
            device: Some(device(person == account.user() && audio.mic_muted())),
            speaking: speaking(talking.iter().any(|&n| user(n) == person)),
            playback: ParticipantPlayback::default(),
            video_tracks: Vec::new(),
        })
        .collect();
    ClientCall::Active(ActiveCallView {
        version: 1,
        account,
        generation: Generation::for_test(1),
        attempt,
        channel,
        phase,
        video_codec: None,
        settings: CallSettings {
            audio,
            ..CallSettings::default()
        },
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
    })
}

/// The client's last call, attempt `attempt` of `account` on `channel`, ended for `reason`.
pub(crate) fn ended(
    account: AccountId,
    attempt: u64,
    channel: Uuid,
    reason: CallEndReason,
) -> ClientCall {
    ClientCall::Ended(CallEnding {
        account,
        attempt: CallAttemptId::from_raw(attempt),
        channel,
        reason,
    })
}

fn device(muted: bool) -> VoiceDeviceState {
    VoiceDeviceState {
        muted,
        camera_on: false,
        screen_sharing: false,
        screen_audio: false,
    }
}

fn speaking(talking: bool) -> SpeakingState {
    if talking {
        SpeakingState::Selected
    } else {
        SpeakingState::NotSelected
    }
}
