//! The shared screen through the coordinator: each share numbered for the engine, the server
//! told with the offer that publishes it, the end of a share fenced by its request, its warning,
//! the server's announcement told to the engine, and the SDK letting go of the source.

use std::{
    any::Any,
    sync::{Arc, Mutex, Weak},
};

use super::{
    coordinator::SessionCalls,
    coordinator_tests::{FakeIceFetcher, Harness, id},
    media_port::{MediaCommand, MediaReportKind},
    model::{CallEndReason, CallError, CallSettings, CallWarning},
    publishing::Publishing,
    screen_share::{ScreenShareEnd, ScreenSource, ScreenTransmission},
};
use crate::ChannelKind;
use papo_api::gateway::{Command, KnownEvent, VoiceJoinedEvent, VoiceState, VoiceStateUpdateEvent};

/// A host's screen: nothing to release.
struct Screen;

impl ScreenSource for Screen {
    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }
}

fn screen() -> Arc<dyn ScreenSource> {
    Arc::new(Screen)
}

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

/// Each `SetScreenShare` the engine got: whether it shares, and the request.
fn share_commands(commands: &[MediaCommand]) -> Vec<(bool, u64)> {
    commands
        .iter()
        .filter_map(|command| match command {
            MediaCommand::SetScreenShare { source, request } => Some((source.is_some(), *request)),
            _ => None,
        })
        .collect()
}

/// What each `ScreenAnnounced` told the engine, in order.
fn announcements(commands: &[MediaCommand]) -> Vec<bool> {
    commands
        .iter()
        .filter_map(|command| match command {
            MediaCommand::ScreenAnnounced { announced } => Some(*announced),
            _ => None,
        })
        .collect()
}

/// An offer from the engine that publishes a screen as `screen`.
fn offer(screen: bool) -> MediaReportKind {
    MediaReportKind::LocalOffer {
        sdp: "v=0".into(),
        publishing: Publishing {
            camera: false,
            screen,
        },
    }
}

fn ended(end: ScreenShareEnd, request: u64) -> MediaReportKind {
    MediaReportKind::ScreenShareEnded { end, request }
}

/// The engine saying how the share of `request` is sent.
fn transmission(transmission: ScreenTransmission, request: u64) -> MediaReportKind {
    MediaReportKind::ScreenTransmission {
        transmission,
        request,
    }
}

/// The server's state of `user` in `channel`, sharing as `screen_sharing`.
fn share_state(channel: crate::Uuid, user: crate::Uuid, screen_sharing: bool) -> KnownEvent {
    KnownEvent::VoiceStateUpdate(Box::new(VoiceStateUpdateEvent {
        channel_id: channel.to_string(),
        user_id: user.to_string(),
        muted: true,
        camera_on: false,
        screen_sharing,
        screen_audio: false,
    }))
}

#[tokio::test(start_paused = true)]
async fn a_share_is_numbered_for_the_engine_and_the_server_hears_it_with_the_offer() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    h.drain_sent_commands();

    call.start_screen_share(screen()).unwrap();
    assert_eq!(
        call.snapshot().screen_share,
        Some(ScreenTransmission::Starting)
    );
    // Nothing is said to the server until the engine offers the share.
    assert!(h.drain_sent_commands().is_empty());
    lease.emit(offer(true));
    tokio::task::yield_now().await;

    call.stop_screen_share().unwrap();
    // Stopping twice asks nothing more.
    call.stop_screen_share().unwrap();
    assert_eq!(call.snapshot().screen_share, None);
    lease.emit(offer(false));
    tokio::task::yield_now().await;

    assert_eq!(share_commands(&lease.commands()), [(true, 1), (false, 2)]);
    assert!(matches!(
        h.drain_sent_commands().as_slice(),
        [
            Command::ScreenShareStart { .. },
            Command::VoiceOffer { .. },
            Command::ScreenShareStop { .. },
            Command::VoiceOffer { .. },
        ]
    ));
}

#[tokio::test(start_paused = true)]
async fn the_end_of_an_earlier_share_never_stops_a_later_one() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    call.start_screen_share(screen()).unwrap();
    // Another screen chosen before the first one's end arrived.
    call.start_screen_share(screen()).unwrap();

    lease.emit(ended(ScreenShareEnd::Failed, 1));
    tokio::task::yield_now().await;
    let snapshot = call.snapshot();
    assert_eq!(snapshot.screen_share, Some(ScreenTransmission::Starting));
    assert_eq!(snapshot.warnings, Vec::<CallWarning>::new());

    lease.emit(ended(ScreenShareEnd::Failed, 2));
    tokio::task::yield_now().await;
    let snapshot = call.snapshot();
    assert_eq!(snapshot.screen_share, None);
    assert_eq!(snapshot.warnings, [CallWarning::ScreenShareFailed]);
    assert!(snapshot.phase.is_active());

    // Sharing again clears what the failure said.
    call.start_screen_share(screen()).unwrap();
    assert_eq!(call.snapshot().warnings, Vec::<CallWarning>::new());
}

#[tokio::test(start_paused = true)]
async fn a_share_the_person_stopped_outside_the_call_ends_without_a_warning() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    call.start_screen_share(screen()).unwrap();
    lease.emit(transmission(ScreenTransmission::Sending, 1));
    tokio::task::yield_now().await;
    assert_eq!(
        call.snapshot().screen_share,
        Some(ScreenTransmission::Sending)
    );

    lease.emit(ended(ScreenShareEnd::Ended, 1));
    // A report that raced the end belongs to the share that ended.
    lease.emit(transmission(ScreenTransmission::Sending, 1));
    tokio::task::yield_now().await;

    let snapshot = call.snapshot();
    assert_eq!(snapshot.screen_share, None);
    assert_eq!(snapshot.warnings, Vec::<CallWarning>::new());
}

#[tokio::test(start_paused = true)]
async fn the_sdk_lets_go_of_a_source_that_is_replaced_ends_or_stops() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    let (first, second, third) = (screen(), screen(), screen());
    // Each is held here, by the SDK and by the fake engine's record of its command.
    let held_by_sdk = |source: &Arc<dyn ScreenSource>| Arc::strong_count(source) == 3;

    call.start_screen_share(Arc::clone(&first)).unwrap();
    assert!(held_by_sdk(&first));
    call.start_screen_share(Arc::clone(&second)).unwrap();
    assert!(!held_by_sdk(&first), "replaced");

    lease.emit(ended(ScreenShareEnd::Ended, 2));
    tokio::task::yield_now().await;
    assert!(!held_by_sdk(&second), "ended");

    call.start_screen_share(Arc::clone(&third)).unwrap();
    assert!(held_by_sdk(&third));
    call.stop_screen_share().unwrap();
    assert!(!held_by_sdk(&third), "stopped");
}

#[tokio::test(start_paused = true)]
async fn the_end_of_a_call_lets_go_of_its_share_whatever_ended_it() {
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
        let source = screen();
        call.start_screen_share(Arc::clone(&source)).unwrap();
        let held = Arc::strong_count(&source);

        h.calls
            .end_active(reason, Some(&tokio::runtime::Handle::current()));

        assert!(lease.is_stopped(), "{reason:?}");
        assert_eq!(Arc::strong_count(&source), held - 1, "{reason:?}");
        assert_eq!(call.snapshot().screen_share, None, "{reason:?}");
        assert_eq!(
            call.start_screen_share(screen()),
            Err(CallError::Ended),
            "{reason:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_share_chosen_before_the_engine_started_reaches_it() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let (ice, release) = FakeIceFetcher::with_gate();
    let call = h.join_arriving(c1, CallSettings::default(), ice).unwrap();

    call.start_screen_share(screen()).unwrap();
    call.start_screen_share(screen()).unwrap();
    release.send(Ok(Vec::new())).unwrap();
    let lease = h.media.wait_lease(1).await;

    assert_eq!(share_commands(&lease.commands()), [(true, 2)]);
}

#[tokio::test(start_paused = true)]
async fn the_engine_hears_each_change_of_the_server_announcing_its_own_share_only() {
    let (me, role, c1, other) = (id(10), id(20), id(30), id(40));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    call.start_screen_share(screen()).unwrap();

    h.deliver(share_state(c1, other, true));
    h.deliver(share_state(c1, me, false));
    h.deliver(share_state(c1, me, true));
    h.deliver(share_state(c1, me, true));
    h.deliver(share_state(c1, me, false));
    tokio::task::yield_now().await;

    assert_eq!(announcements(&lease.commands()), [true, false]);
}

#[tokio::test(start_paused = true)]
async fn an_offer_publishing_the_camera_and_a_screen_tells_both_before_it() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    call.set_camera(true).unwrap();
    call.start_screen_share(screen()).unwrap();
    h.drain_sent_commands();

    lease.emit(MediaReportKind::LocalOffer {
        sdp: "v=0".into(),
        publishing: Publishing {
            camera: true,
            screen: true,
        },
    });
    tokio::task::yield_now().await;

    assert!(matches!(
        h.drain_sent_commands().as_slice(),
        [
            Command::VoiceCamera { on: true, .. },
            Command::ScreenShareStart { .. },
            Command::VoiceOffer { .. },
        ]
    ));
}

/// A host's screen that notes, when released, whether the SDK's state was free then.
struct Watching {
    calls: Weak<SessionCalls>,
    released_unlocked: Arc<Mutex<Option<bool>>>,
}

impl ScreenSource for Watching {
    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        let unlocked = self
            .calls
            .upgrade()
            .is_some_and(|calls| calls.state.try_lock().is_ok());
        *self.released_unlocked.lock().unwrap() = Some(unlocked);
    }
}

#[tokio::test(start_paused = true)]
async fn a_source_the_sdk_lets_go_of_is_released_outside_its_lock() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    let watching = || {
        let released_unlocked = Arc::new(Mutex::new(None));
        let source: Arc<dyn ScreenSource> = Arc::new(Watching {
            calls: Arc::downgrade(&h.calls),
            released_unlocked: Arc::clone(&released_unlocked),
        });
        (source, released_unlocked)
    };

    // The engine is done with each command, so the SDK holds the last reference.
    let (replaced, replaced_released) = watching();
    call.start_screen_share(replaced).unwrap();
    lease.clear_commands();
    call.start_screen_share(screen()).unwrap();
    assert_eq!(*replaced_released.lock().unwrap(), Some(true), "replaced");

    let (failed, failed_released) = watching();
    call.start_screen_share(failed).unwrap();
    lease.clear_commands();
    lease.emit(ended(ScreenShareEnd::Failed, 3));
    tokio::task::yield_now().await;
    assert_eq!(*failed_released.lock().unwrap(), Some(true), "ended");

    let (last, last_released) = watching();
    call.start_screen_share(last).unwrap();
    lease.clear_commands();
    h.calls.end_active(
        CallEndReason::LocalLeave,
        Some(&tokio::runtime::Handle::current()),
    );
    assert_eq!(*last_released.lock().unwrap(), Some(true), "the call ended");
}

#[tokio::test(start_paused = true)]
async fn a_replacement_share_ignores_a_late_report_about_the_share_it_replaced() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let mut h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    joined(&mut h, c1, me).await;
    call.start_screen_share(screen()).unwrap();
    call.start_screen_share(screen()).unwrap();
    assert_eq!(
        call.snapshot().screen_share,
        Some(ScreenTransmission::Starting)
    );

    // The first share's report, sent before the engine took the second.
    lease.emit(transmission(ScreenTransmission::Sending, 1));
    tokio::task::yield_now().await;
    assert_eq!(
        call.snapshot().screen_share,
        Some(ScreenTransmission::Starting),
        "the replacement isn't sent yet"
    );

    lease.emit(transmission(ScreenTransmission::Sending, 2));
    tokio::task::yield_now().await;
    assert_eq!(
        call.snapshot().screen_share,
        Some(ScreenTransmission::Sending)
    );
}
