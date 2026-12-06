//! A share's sound received on request (`CallHandle::set_screen_audio_interest`): kept apart
//! from video interest, bounded to the call's two screen-audio lines, given to the engine only
//! while asked for, and asked for again when a share stops and starts.

use super::{
    coordinator::SessionCalls,
    fake_media::FakeMediaFactory,
    fifo::VoiceCommandReceiver,
    handle::CallHandle,
    lease::ClientCallLease,
    media_port::{AudioRoute, MediaCommand, MediaReportKind},
    model::{AudioSource, CallConfig, VideoKind, VideoTarget},
    regression_tests::{
        account, deliver_error, deliver_joined, deliver_video_routes, id, join_now, next_sent,
        resources,
    },
};
use crate::{ConnectionState, Generation, Uuid};
use papo_api::gateway::{
    Command, Event, KnownEvent, TrackKind, VoiceAnswerEvent, VoiceAudioRoute,
    VoiceAudioRoutesEvent, VoiceState, VoiceStateUpdateEvent, VoiceVideoRoute,
};
use std::{sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

const GENERATION: Generation = Generation::for_test(1);
const CHANNEL: Uuid = Uuid::from_u128(100);
const ME: u128 = 10;

/// A connected call in `CHANNEL` (the first answer in, so subscriptions may go), with `members`.
struct Call {
    calls: Arc<SessionCalls>,
    handle: CallHandle,
    media: Arc<FakeMediaFactory>,
    rx: VoiceCommandReceiver,
    rt: tokio::runtime::Handle,
}

/// Someone in the call: whether they share, and whether their share sends sound.
fn member(user: Uuid, sharing: bool, sound: bool) -> VoiceState {
    VoiceState {
        user_id: user.to_string(),
        muted: false,
        camera_on: true,
        screen_sharing: sharing,
        screen_audio: sound,
    }
}

async fn connected(members: Vec<VoiceState>) -> Call {
    let rt = tokio::runtime::Handle::current();
    let me = account(ME);
    let calls = SessionCalls::new(
        me,
        GENERATION,
        CallConfig::default(),
        Arc::new(ClientCallLease::default()),
    );
    let mut rx = calls.attach_socket(GENERATION);
    calls.on_connection_status(
        GENERATION,
        ConnectionState::Online,
        &resources(GENERATION, me.user(), id(20), &[CHANNEL]),
        Some(&rt),
    );
    let media = Arc::new(FakeMediaFactory::new());
    let handle = join_now(&calls, &media, CHANNEL, &CancellationToken::new(), &rt);
    assert!(matches!(
        next_sent(&calls, GENERATION, &mut rx).await,
        Command::VoiceJoin { .. }
    ));
    deliver_joined(&calls, GENERATION, CHANNEL, "p1", members, &rt);
    media
        .latest_lease()
        .unwrap()
        .emit(MediaReportKind::LocalOffer {
            sdp: "v=0\r\n".into(),
            publishing: super::publishing::Publishing::default(),
        });
    assert!(matches!(
        next_sent(&calls, GENERATION, &mut rx).await,
        Command::VoiceOffer { .. }
    ));
    calls.on_gateway_event(
        GENERATION,
        &Event::Known(KnownEvent::VoiceAnswer(Box::new(VoiceAnswerEvent {
            channel_id: CHANNEL.to_string(),
            peer_id: "p1".into(),
            sdp: "v=0\r\n".into(),
        }))),
        &rt,
    );
    Call {
        calls,
        handle,
        media,
        rx,
        rt,
    }
}

/// What a track command asks of whom.
#[derive(Debug, PartialEq, Eq)]
enum Sent {
    Subscribe(Uuid, &'static str),
    Unsubscribe(Uuid, &'static str),
}

fn kind_name(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Video => "video",
        TrackKind::Screen => "screen",
        TrackKind::ScreenAudio => "screen_audio",
    }
}

impl Call {
    /// The track commands sent so far, waiting out the subscribe pacing in between.
    async fn sent(&mut self) -> Vec<Sent> {
        let mut out = Vec::new();
        for _ in 0..8 {
            tokio::time::advance(Duration::from_millis(210)).await;
            tokio::task::yield_now().await;
            while let Some(item) = self.rx.try_recv() {
                if !self.calls.should_send(&item, GENERATION) {
                    continue;
                }
                match item.command {
                    Command::TrackSubscribe {
                        publisher_id, kind, ..
                    } => out.push(Sent::Subscribe(
                        publisher_id.parse().unwrap(),
                        kind_name(kind),
                    )),
                    Command::TrackUnsubscribe {
                        publisher_id, kind, ..
                    } => out.push(Sent::Unsubscribe(
                        publisher_id.parse().unwrap(),
                        kind_name(kind),
                    )),
                    _ => {}
                }
            }
        }
        out
    }

    fn state(&self, user: Uuid, sharing: bool, sound: bool) {
        self.calls.on_gateway_event(
            GENERATION,
            &Event::Known(KnownEvent::VoiceStateUpdate(Box::new(
                VoiceStateUpdateEvent {
                    channel_id: CHANNEL.to_string(),
                    user_id: user.to_string(),
                    muted: false,
                    camera_on: true,
                    screen_sharing: sharing,
                    screen_audio: sound,
                },
            ))),
            &self.rt,
        );
    }

    fn audio_routes(&self, revision: u64, routes: &[(&str, Uuid, &str)]) {
        let routes = routes
            .iter()
            .map(|(track, user, kind)| VoiceAudioRoute {
                track_id: (*track).into(),
                user_id: user.to_string(),
                kind: (*kind).into(),
            })
            .collect();
        self.calls.on_gateway_event(
            GENERATION,
            &Event::Known(KnownEvent::VoiceAudioRoutes(Box::new(
                VoiceAudioRoutesEvent {
                    channel_id: CHANNEL.to_string(),
                    peer_id: "p1".into(),
                    revision,
                    routes,
                },
            ))),
            &self.rt,
        );
    }

    /// The screen-audio routes the engine was last told it may play.
    fn engine_screen_routes(&self) -> Vec<AudioRoute> {
        self.media
            .latest_lease()
            .unwrap()
            .commands()
            .into_iter()
            .rev()
            .find_map(|command| match command {
                MediaCommand::SetAudioRoutes { routes, .. } => Some(routes),
                _ => None,
            })
            .unwrap_or_default()
            .into_iter()
            .filter(|route| route.source == AudioSource::Screen)
            .collect()
    }
}

#[tokio::test(start_paused = true)]
async fn a_share_s_sound_and_its_picture_are_asked_for_apart() {
    let ana = id(11);
    let mut call = connected(vec![member(ana, true, true)]).await;
    let screen = VideoTarget {
        participant: ana,
        kind: VideoKind::Screen,
    };

    call.handle.set_video_interest(vec![screen]).unwrap();
    assert_eq!(call.sent().await, [Sent::Subscribe(ana, "screen")]);
    call.handle.set_screen_audio_interest(vec![ana]).unwrap();
    assert_eq!(call.sent().await, [Sent::Subscribe(ana, "screen_audio")]);

    // The picture going away leaves the sound.
    call.handle.set_video_interest(Vec::new()).unwrap();
    assert_eq!(call.sent().await, [Sent::Unsubscribe(ana, "screen")]);
    // And the sound going away leaves a picture.
    call.handle.set_video_interest(vec![screen]).unwrap();
    call.handle.set_screen_audio_interest(Vec::new()).unwrap();
    assert_eq!(
        call.sent().await,
        [
            Sent::Subscribe(ana, "screen"),
            Sent::Unsubscribe(ana, "screen_audio")
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn the_engine_plays_a_share_s_sound_only_while_it_is_asked_for() {
    let ana = id(11);
    let mut call = connected(vec![member(ana, true, true)]).await;
    // A route for a share nobody asked for (stale, or the server's mistake) stays silent.
    call.audio_routes(
        1,
        &[
            ("papo-audio-0", ana, "audio"),
            ("papo-screen-audio-0", ana, "screen_audio"),
        ],
    );
    assert_eq!(call.engine_screen_routes(), []);

    call.handle.set_screen_audio_interest(vec![ana]).unwrap();
    assert_eq!(call.sent().await, [Sent::Subscribe(ana, "screen_audio")]);
    assert_eq!(
        call.engine_screen_routes(),
        [AudioRoute {
            track_id: "papo-screen-audio-0".into(),
            user: ana,
            source: AudioSource::Screen,
        }]
    );

    // Withdrawn: silent at once, before the server releases the slot.
    call.handle.set_screen_audio_interest(Vec::new()).unwrap();
    assert_eq!(call.engine_screen_routes(), []);
    assert_eq!(call.sent().await, [Sent::Unsubscribe(ana, "screen_audio")]);
}

#[tokio::test(start_paused = true)]
async fn two_shares_are_heard_at_once_and_a_third_waits_for_a_slot() {
    let (ana, beto, caio) = (id(11), id(12), id(13));
    let mut call = connected(vec![
        member(ana, true, true),
        member(beto, true, true),
        member(caio, true, true),
    ])
    .await;
    call.handle
        .set_screen_audio_interest(vec![ana, beto, caio])
        .unwrap();
    assert_eq!(
        call.sent().await,
        [
            Sent::Subscribe(ana, "screen_audio"),
            Sent::Subscribe(beto, "screen_audio")
        ]
    );
    // Ana stops sharing: the server freed her slot, and Caio takes it.
    call.state(ana, false, false);
    assert_eq!(call.sent().await, [Sent::Subscribe(caio, "screen_audio")]);
}

#[tokio::test(start_paused = true)]
async fn a_share_is_asked_for_its_sound_only_while_it_sends_some_and_again_when_it_restarts() {
    let ana = id(11);
    let mut call = connected(vec![member(ana, true, false)]).await;
    call.handle.set_screen_audio_interest(vec![ana]).unwrap();
    assert_eq!(call.sent().await, [], "a share without sound");
    call.state(ana, true, true);
    assert_eq!(call.sent().await, [Sent::Subscribe(ana, "screen_audio")]);
    // Stopped: the server released it, so nothing goes on the wire.
    call.state(ana, false, false);
    assert_eq!(call.sent().await, []);
    call.state(ana, true, true);
    assert_eq!(call.sent().await, [Sent::Subscribe(ana, "screen_audio")]);
}

#[tokio::test(start_paused = true)]
async fn your_own_share_is_never_asked_for() {
    let me = id(ME);
    let mut call = connected(vec![member(me, true, true)]).await;
    call.handle.set_screen_audio_interest(vec![me]).unwrap();
    assert_eq!(call.sent().await, []);
}

#[tokio::test(start_paused = true)]
async fn a_refused_share_is_asked_again_while_a_routed_picture_stays() {
    let ana = id(11);
    let mut call = connected(vec![member(ana, true, true)]).await;
    let camera = VideoTarget {
        participant: ana,
        kind: VideoKind::Camera,
    };
    call.handle.set_video_interest(vec![camera]).unwrap();
    call.handle.set_screen_audio_interest(vec![ana]).unwrap();
    assert_eq!(
        call.sent().await,
        [
            Sent::Subscribe(ana, "video"),
            Sent::Subscribe(ana, "screen_audio")
        ]
    );
    deliver_video_routes(
        &call.calls,
        GENERATION,
        CHANNEL,
        "p1",
        1,
        vec![VoiceVideoRoute {
            track_id: "papo-video-0".into(),
            user_id: ana.to_string(),
            kind: "video".into(),
            rtp_route_id: Some(1),
        }],
        &call.rt,
    );
    // The server's slots were still held a moment: refused, and nothing names which.
    // Because video is already routed and only screen audio is unrouted, this must not falsely
    // warn that video slots are full.
    deliver_error(
        &call.calls,
        GENERATION,
        "voice-room-full",
        Some(CHANNEL),
        &call.rt,
    );
    assert!(
        !call
            .handle
            .snapshot()
            .warnings
            .contains(&papo_sdk_warning_video_slots_full()),
        "screen-audio room-full must not raise VideoSlotsFull"
    );
    assert_eq!(call.sent().await, [Sent::Subscribe(ana, "screen_audio")]);
}

fn papo_sdk_warning_video_slots_full() -> crate::calls::model::CallWarning {
    crate::calls::model::CallWarning::VideoSlotsFull
}

#[tokio::test(start_paused = true)]
async fn whoever_leaves_is_no_longer_asked_for() {
    let ana = id(11);
    let mut call = connected(vec![member(ana, true, true)]).await;
    call.handle.set_screen_audio_interest(vec![ana]).unwrap();
    assert_eq!(call.sent().await, [Sent::Subscribe(ana, "screen_audio")]);
    call.calls.on_gateway_event(
        GENERATION,
        &Event::Known(KnownEvent::VoiceLeave(Box::new(
            papo_api::gateway::VoiceLeaveEvent {
                channel_id: CHANNEL.to_string(),
                user_id: ana.to_string(),
                peer_id: String::new(),
            },
        ))),
        &call.rt,
    );
    assert_eq!(call.engine_screen_routes(), []);
    // Back with a share: their sound is asked for again (the interest outlives a departure).
    call.state(ana, true, true);
    assert_eq!(call.sent().await, [Sent::Subscribe(ana, "screen_audio")]);
}
