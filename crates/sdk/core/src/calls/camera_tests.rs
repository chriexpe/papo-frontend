//! The local camera through the coordinator: intent, the server's flag told with the offer that
//! publishes it, the server's announcement told to the engine, a failure that turns
//! the camera off only for the request it belongs to, its warnings, and the local preview's
//! binding, replacement and revocation across the attempt's life.

use std::sync::Arc;

use super::{
    coordinator_tests::{FakeIceFetcher, Harness, id},
    fake_media::FakeVideoDestination,
    media_port::{
        CameraFailure, CaptureState, MediaCommand, MediaReportKind, VideoDestination,
        VideoDestinationId,
    },
    model::{CallEndReason, CallError, CallSettings, CallWarning},
    publishing::Publishing,
};
use crate::ChannelKind;
use papo_api::gateway::{Command, KnownEvent, VoiceJoinedEvent, VoiceState, VoiceStateUpdateEvent};

/// Takes the `voice_join` the call sent, then admits it, as the server would.
async fn joined(h: &mut Harness, channel: crate::Uuid, me: crate::Uuid) {
    assert!(matches!(
        h.next_sent_command().await,
        Command::VoiceJoin { .. }
    ));
    h.deliver(KnownEvent::VoiceJoined(Box::new(VoiceJoinedEvent {
        channel_id: channel.to_string(),
        peer_id: "p1".into(),
        video_codec: "vp8".into(),
        members: vec![VoiceState {
            user_id: me.to_string(),
            muted: true,
            ..Default::default()
        }],
        active_speakers: Vec::new(),
    })));
}

fn camera_wire(commands: &[Command]) -> Vec<bool> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::VoiceCamera { on, .. } => Some(*on),
            _ => None,
        })
        .collect()
}

fn camera_commands(commands: &[MediaCommand]) -> Vec<(bool, u64)> {
    commands
        .iter()
        .filter_map(|command| match command {
            MediaCommand::SetCamera { on, request } => Some((*on, *request)),
            _ => None,
        })
        .collect()
}

/// The destination each `SetLocalPreview` named, in order: `None` for a stop.
fn preview_commands(commands: &[MediaCommand]) -> Vec<Option<VideoDestinationId>> {
    commands
        .iter()
        .filter_map(|command| match command {
            MediaCommand::SetLocalPreview { destination } => {
                Some(destination.as_ref().map(|destination| destination.id()))
            }
            _ => None,
        })
        .collect()
}

/// What each `CameraAnnounced` told the engine, in order.
fn announcements(commands: &[MediaCommand]) -> Vec<bool> {
    commands
        .iter()
        .filter_map(|command| match command {
            MediaCommand::CameraAnnounced { announced } => Some(*announced),
            _ => None,
        })
        .collect()
}

/// The server's state of `user` in `channel`, with the camera as `camera_on`.
fn camera_state(channel: crate::Uuid, user: crate::Uuid, camera_on: bool) -> KnownEvent {
    KnownEvent::VoiceStateUpdate(Box::new(VoiceStateUpdateEvent {
        channel_id: channel.to_string(),
        user_id: user.to_string(),
        muted: true,
        camera_on,
        screen_sharing: false,
        screen_audio: false,
    }))
}

fn destination(raw: u64) -> Arc<FakeVideoDestination> {
    Arc::new(FakeVideoDestination::new(VideoDestinationId::from_raw(raw)))
}

fn failed(failure: CameraFailure, request: u64) -> MediaReportKind {
    MediaReportKind::CameraFailed { failure, request }
}

/// An offer from the engine that publishes the camera as `camera`.
fn offer(camera: bool) -> MediaReportKind {
    MediaReportKind::LocalOffer {
        sdp: "v=0".into(),
        publishing: Publishing {
            camera,
            screen: false,
        },
    }
}

#[tokio::test(start_paused = true)]
async fn each_camera_request_is_numbered_and_the_server_hears_it_with_the_offer() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    h.drain_sent_commands();

    call.set_camera(true).unwrap();
    call.set_camera(false).unwrap();
    call.set_camera(true).unwrap();

    assert_eq!(
        camera_commands(&lease.commands()),
        [(true, 1), (false, 2), (true, 3)]
    );
    // Pressing tells the server nothing: an intent it holds would class the lines of an offer
    // made for another reason.
    assert_eq!(camera_wire(&h.drain_sent_commands()), Vec::<bool>::new());
    assert!(call.snapshot().settings.camera_on);

    lease.emit(offer(true));
    lease.emit(offer(true));
    lease.emit(offer(false));
    tokio::task::yield_now().await;
    let sent = h.drain_sent_commands();
    assert!(matches!(
        sent.as_slice(),
        [
            Command::VoiceCamera { on: true, .. },
            Command::VoiceOffer { .. },
            Command::VoiceOffer { .. },
            Command::VoiceCamera { on: false, .. },
            Command::VoiceOffer { .. },
        ]
    ));
}

#[tokio::test(start_paused = true)]
async fn a_failed_camera_turns_off_here_and_with_the_next_offer_on_the_server() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    call.set_muted(false).unwrap();
    call.set_camera(true).unwrap();
    lease.emit(offer(true));
    tokio::task::yield_now().await;
    h.drain_sent_commands();
    let sent_to_engine = lease.commands().len();

    lease.emit(MediaReportKind::CameraCapture(CaptureState::Unavailable));
    lease.emit(failed(CameraFailure::Busy, 1));
    tokio::task::yield_now().await;

    let snapshot = call.snapshot();
    assert!(!snapshot.settings.camera_on);
    assert_eq!(snapshot.camera_capture, CaptureState::Unavailable);
    assert_eq!(snapshot.warnings, [CallWarning::CameraBusy]);
    assert!(snapshot.phase.is_active());
    assert!(!snapshot.settings.audio.mic_muted());
    // The engine already stopped: nothing more is asked of it, and its offer tells the server.
    assert_eq!(lease.commands().len(), sent_to_engine);
    assert_eq!(camera_wire(&h.drain_sent_commands()), Vec::<bool>::new());
    lease.emit(offer(false));
    tokio::task::yield_now().await;
    assert_eq!(camera_wire(&h.drain_sent_commands()), [false]);
}

#[tokio::test(start_paused = true)]
async fn a_failure_of_an_earlier_request_never_turns_off_a_later_one() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    call.set_camera(true).unwrap();
    // Asked again before the first request's failure arrived.
    call.set_camera(false).unwrap();
    call.set_camera(true).unwrap();
    h.drain_sent_commands();

    lease.emit(failed(CameraFailure::Unavailable, 1));
    tokio::task::yield_now().await;

    let snapshot = call.snapshot();
    assert!(snapshot.settings.camera_on);
    assert_eq!(snapshot.warnings, [CallWarning::CameraUnavailable]);
    assert_eq!(camera_wire(&h.drain_sent_commands()), Vec::<bool>::new());

    // The latest request's own failure does turn it off.
    lease.emit(failed(CameraFailure::Unavailable, 3));
    tokio::task::yield_now().await;
    assert!(!call.snapshot().settings.camera_on);
}

#[tokio::test(start_paused = true)]
async fn camera_warnings_last_until_the_camera_is_asked_for_or_captures_again() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    call.set_camera(true).unwrap();

    lease.emit(failed(CameraFailure::Busy, 1));
    tokio::task::yield_now().await;
    assert_eq!(call.snapshot().warnings, [CallWarning::CameraBusy]);

    // Another failure replaces it rather than adding one.
    lease.emit(failed(CameraFailure::Unavailable, 1));
    tokio::task::yield_now().await;
    assert_eq!(call.snapshot().warnings, [CallWarning::CameraUnavailable]);

    // Asking again starts afresh, so a second failure is a new warning.
    call.set_camera(true).unwrap();
    assert_eq!(call.snapshot().warnings, Vec::<CallWarning>::new());
    lease.emit(failed(CameraFailure::Busy, 2));
    tokio::task::yield_now().await;
    assert_eq!(call.snapshot().warnings, [CallWarning::CameraBusy]);

    // The camera capturing again clears it too.
    lease.emit(MediaReportKind::CameraCapture(CaptureState::Active));
    tokio::task::yield_now().await;
    assert_eq!(call.snapshot().warnings, Vec::<CallWarning>::new());
}

#[tokio::test(start_paused = true)]
async fn a_preview_is_bound_replaced_and_unbound_without_touching_publication() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    h.drain_sent_commands();
    let (first, second) = (destination(1), destination(2));

    call.bind_local_preview(Arc::clone(&first) as Arc<dyn VideoDestination>)
        .unwrap();
    // The same destination again changes nothing.
    call.bind_local_preview(Arc::clone(&first) as Arc<dyn VideoDestination>)
        .unwrap();
    assert_eq!(
        call.snapshot().local_preview,
        Some(VideoDestinationId::from_raw(1))
    );
    call.bind_local_preview(Arc::clone(&second) as Arc<dyn VideoDestination>)
        .unwrap();
    assert!(first.is_revoked());
    assert!(!second.is_revoked());
    call.unbind_local_preview().unwrap();
    call.unbind_local_preview().unwrap();
    assert!(second.is_revoked());
    assert_eq!(call.snapshot().local_preview, None);

    let commands = lease.commands();
    assert_eq!(
        preview_commands(&commands),
        [
            Some(VideoDestinationId::from_raw(1)),
            Some(VideoDestinationId::from_raw(2)),
            None
        ]
    );
    // A preview is local: no camera request, nothing for the server, intent unchanged.
    assert_eq!(camera_commands(&commands), Vec::<(bool, u64)>::new());
    assert!(h.drain_sent_commands().is_empty());
    assert!(!call.snapshot().settings.camera_on);
}

#[tokio::test(start_paused = true)]
async fn a_preview_and_camera_chosen_before_the_engine_started_reach_it() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let (ice, release) = FakeIceFetcher::with_gate();
    let call = h.join_arriving(c1, CallSettings::default(), ice).unwrap();
    let preview = destination(7);

    // Toggled back to where it started: the engine still learns the request's number.
    call.set_camera(true).unwrap();
    call.set_camera(false).unwrap();
    call.bind_local_preview(Arc::clone(&preview) as Arc<dyn VideoDestination>)
        .unwrap();
    release.send(Ok(Vec::new())).unwrap();
    let lease = h.media.wait_lease(1).await;

    let commands = lease.commands();
    assert_eq!(camera_commands(&commands), [(false, 2)]);
    assert_eq!(
        preview_commands(&commands),
        [Some(VideoDestinationId::from_raw(7))]
    );
    assert!(!preview.is_revoked());
}

#[tokio::test(start_paused = true)]
async fn the_end_of_a_call_revokes_its_preview_whatever_ended_it() {
    for reason in [
        CallEndReason::LocalLeave,
        CallEndReason::Switched,
        CallEndReason::LoggedOut,
        CallEndReason::AccountRemoved,
        CallEndReason::Shutdown,
    ] {
        let (me, role, c1) = (id(10), id(20), id(30));
        let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
        let call = h
            .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
            .unwrap();
        let lease = h.media.wait_lease(1).await;
        joined(&mut h, c1, me).await;
        let preview = destination(3);
        call.bind_local_preview(Arc::clone(&preview) as Arc<dyn VideoDestination>)
            .unwrap();

        h.calls
            .end_active(reason, Some(&tokio::runtime::Handle::current()));

        assert!(preview.is_revoked(), "{reason:?}");
        assert!(lease.is_stopped(), "{reason:?}");
        assert_eq!(call.snapshot().local_preview, None, "{reason:?}");
        assert_eq!(
            call.bind_local_preview(destination(4) as Arc<dyn VideoDestination>),
            Err(CallError::Ended),
            "{reason:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn the_engine_hears_each_change_of_the_server_announcing_its_own_camera_only() {
    let (me, role, c1, other) = (id(10), id(20), id(30), id(40));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    call.set_camera(true).unwrap();

    // Someone else's camera, and a repeat of the same state, tell the engine nothing.
    h.deliver(camera_state(c1, other, true));
    h.deliver(camera_state(c1, me, false));
    h.deliver(camera_state(c1, me, true));
    h.deliver(camera_state(c1, me, true));
    h.deliver(camera_state(c1, me, false));
    tokio::task::yield_now().await;

    assert_eq!(announcements(&lease.commands()), [true, false]);
}
