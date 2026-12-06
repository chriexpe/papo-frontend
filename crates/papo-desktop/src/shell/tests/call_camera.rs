//! The camera and the call's video in the shell, headless (`docs/design.md` §17.2, §17.9): the
//! camera's presses and the access they wait for, what the stage binds and receives as it shows
//! and hides, your preview, and Test camera during a call. No SDK runs: the tests post the SDK's
//! call views and the portal's answers themselves and read the commands the shell sends.

use std::sync::Arc;

use std::time::{Duration, Instant};

use papo_sdk::{CallAttemptId, CallPhase, LocalAudio, Uuid};
use papo_sdk_ui::ClientCall;
use rune::Runtime;
use tokio::sync::mpsc;

use super::calls::{hangout, lumen, open_hangout, sent, with_room};
use super::composer::channel_id;
use super::navigation::click;
use super::{FRAME_S, Shell, tree};
use crate::call::Control;
use crate::call::control::Command;
use crate::call::fixtures::active;
use crate::call_devices::CallDevices;
use crate::call_stage::CAMERA_KEY;
use crate::call_videos::VideoCommand;
use crate::camera_portal::CameraAccess;
use crate::camera_source::CameraSource;
use crate::channel_pane::channel_key;

/// The app with an engine whose camera is `ready` (else access must be asked for first).
pub(super) fn with_camera(ready: bool) -> (Runtime<Shell>, mpsc::UnboundedReceiver<Command>) {
    let (mut rt, inbox) = with_room(&[2], &[]);
    let devices = Arc::new(CallDevices::with_camera(CameraSource::for_test(ready)));
    let tests = papo_call::GstreamerMediaFactory::new(
        Arc::clone(&devices) as Arc<dyn papo_call::MediaDevices>,
        papo_call::ReceiveSlots::default(),
    )
    .device_tests();
    rt.update(move |shell, _| shell.adopt_call_media(devices, tests));
    (rt, inbox)
}

/// The client's call, attempt `attempt` on hangout with person 2, your camera `camera_on`, and
/// person 2's `their_camera`.
pub(super) fn call(attempt: u64, camera_on: bool, their_camera: bool) -> ClientCall {
    let ClientCall::Active(mut view) = active(
        lumen(),
        attempt,
        hangout(),
        CallPhase::Connected,
        LocalAudio::Live,
        &[2],
        &[],
    ) else {
        unreachable!("an active call");
    };
    view.settings.camera_on = camera_on;
    for participant in &mut view.participants {
        if participant.user == Uuid::from_u128(2)
            && let Some(device) = participant.device.as_mut()
        {
            device.camera_on = their_camera;
        }
    }
    ClientCall::Active(view)
}

pub(super) fn post(rt: &mut Runtime<Shell>, call: ClientCall) {
    rt.update(move |shell, tx| {
        shell.client_call_posted(Some(call), tx);
    });
    rt.frame(FRAME_S);
    // The stage is placed in the poll once its room is laid out: a frame later.
    rt.frame(FRAME_S);
}

/// The commands sent, named for what they do.
pub(super) fn said(inbox: &mut mpsc::UnboundedReceiver<Command>) -> Vec<String> {
    sent(inbox)
        .into_iter()
        .map(|command| match command {
            Command::Control { control, .. } => format!("{control:?}"),
            Command::Video { video, .. } => match video {
                VideoCommand::Bind {
                    participant, kind, ..
                } => format!("bind {} {kind:?}", participant.as_u128()),
                VideoCommand::Unbind { participant, .. } => {
                    format!("unbind {}", participant.as_u128())
                }
                VideoCommand::Interest(targets) => format!(
                    "interest {:?}",
                    targets
                        .iter()
                        .map(|target| target.participant.as_u128())
                        .collect::<Vec<_>>()
                ),
                VideoCommand::Preview(Some(_)) => "preview".to_owned(),
                VideoCommand::Preview(None) => "no preview".to_owned(),
            },
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn the_camera_control_turns_the_camera_on_and_off_for_the_call_on_screen() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    sent(&mut inbox);
    click(&mut rt, CAMERA_KEY);
    let sent_now = sent(&mut inbox);
    assert!(
        matches!(
            sent_now.as_slice(),
            [Command::Control { account, attempt, control: Control::Camera(true) }]
                if *account == lumen() && *attempt == CallAttemptId::from_raw(7)
        ),
        "{sent_now:?}"
    );
    post(&mut rt, call(7, true, false));
    sent(&mut inbox);
    click(&mut rt, CAMERA_KEY);
    assert_eq!(said(&mut inbox), ["Camera(false)"]);
}

#[test]
fn without_access_the_press_asks_first_and_a_refusal_turns_nothing_on() {
    let (mut rt, mut inbox) = with_camera(false);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    sent(&mut inbox);
    click(&mut rt, CAMERA_KEY);
    assert_eq!(
        said(&mut inbox),
        Vec::<String>::new(),
        "waits for the portal"
    );

    rt.update(|shell, tx| {
        shell.camera_access_answered(CameraAccess::Declined, tx);
    });
    rt.frame(FRAME_S);
    assert_eq!(said(&mut inbox), Vec::<String>::new());
    let tree_now = tree(&rt);
    assert!(
        tree_now.contains("Papo isn't allowed to use the camera"),
        "{tree_now}"
    );

    // Pressed again, granted: on, for the call it was pressed in.
    click(&mut rt, CAMERA_KEY);
    rt.update(|shell, tx| {
        let remote = std::os::unix::net::UnixStream::pair().unwrap().0.into();
        shell.camera_access_answered(CameraAccess::Granted(remote), tx);
    });
    assert_eq!(said(&mut inbox), ["Camera(true)"]);
}

#[test]
fn access_granted_after_the_call_changed_turns_nothing_on() {
    let (mut rt, mut inbox) = with_camera(false);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    click(&mut rt, CAMERA_KEY);
    post(&mut rt, call(8, false, false));
    sent(&mut inbox);
    rt.update(|shell, tx| {
        let remote = std::os::unix::net::UnixStream::pair().unwrap().0.into();
        shell.camera_access_answered(CameraAccess::Granted(remote), tx);
    });
    assert!(
        said(&mut inbox).is_empty(),
        "the call it was pressed in is over"
    );
}

#[test]
fn a_camera_is_received_only_while_the_stage_shows_in_a_window_that_shows() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    assert_eq!(said(&mut inbox), ["bind 2 Camera", "interest [2]"]);

    rt.update(|shell, tx| shell.window_visibility(false, tx));
    assert_eq!(
        said(&mut inbox),
        ["interest []"],
        "a hidden window receives none"
    );
    rt.update(|shell, tx| shell.window_visibility(true, tx));
    assert_eq!(said(&mut inbox), ["interest [2]"]);

    // Another conversation: the video you watched follows you (the floating video), with no
    // second subscription; hidden, nothing receives it, still bound.
    click(&mut rt, &channel_key(&channel_id(1)));
    rt.frame(FRAME_S);
    assert_eq!(
        said(&mut inbox),
        Vec::<String>::new(),
        "the same video, kept"
    );
    assert!(
        rt.find(crate::shell::call_presentation::FLOATING_VIDEO_KEY)
            .is_some()
    );
    rt.update(|shell, _| shell.call_video_pressed());
    assert_eq!(said(&mut inbox), ["interest []"]);
    open_hangout(&mut rt);
    rt.frame(FRAME_S);
    assert_eq!(said(&mut inbox), ["interest [2]"], "no second binding");
}

#[test]
fn your_preview_is_bound_while_your_tile_shows_it() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, true, false));
    assert_eq!(said(&mut inbox), ["preview"]);
    assert!(
        rt.find(&format!("call-tile-{}", lumen().user())).is_some(),
        "{}",
        tree(&rt)
    );
    post(&mut rt, call(7, false, false));
    assert_eq!(said(&mut inbox), ["no preview"], "off: the camera closes");
}

#[test]
fn test_camera_during_a_call_shows_the_call_s_own_preview_until_its_page_goes() {
    let (mut rt, mut inbox) = with_camera(true);
    post(&mut rt, call(7, false, false));
    sent(&mut inbox);
    rt.update(Shell::open_voice_settings);
    rt.frame(FRAME_S);
    rt.update(|shell, _| shell.start_camera_test());
    rt.frame(FRAME_S);
    assert_eq!(said(&mut inbox), ["preview"], "one capture: the call's");

    rt.update(|shell, _| shell.close_settings());
    rt.frame(FRAME_S);
    assert_eq!(said(&mut inbox), ["no preview"]);
    assert!(rt.state.voice.camera_test.is_none());
}

#[test]
fn the_camera_beside_join_turns_on_once_it_may_be_opened() {
    let (mut rt, mut inbox) = with_camera(true);
    open_hangout(&mut rt);
    click(&mut rt, CAMERA_KEY);
    click(&mut rt, crate::call_stage::JOIN_KEY);
    let sent_now = sent(&mut inbox);
    assert!(
        matches!(
            sent_now.as_slice(),
            [Command::Join { settings, .. }] if settings.camera_on
        ),
        "{sent_now:?}"
    );
}

/// A frame of `width` × `height` reaching person 2's camera presenter.
pub(super) fn their_frame(rt: &mut Runtime<Shell>, width: i32, height: i32) {
    frame_to(rt, papo_sdk::VideoKind::Camera, width, height);
}

/// A frame of `width` × `height` reaching person 2's `kind` presenter, as their decoder would
/// send it.
pub(super) fn frame_to(
    rt: &mut Runtime<Shell>,
    kind: papo_sdk::VideoKind,
    width: i32,
    height: i32,
) {
    use gstreamer as gst;
    gst::init().unwrap();
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "NV12")
        .field("width", width)
        .field("height", height)
        .field("colorimetry", "bt709")
        .build();
    let info = gstreamer_video::VideoInfo::from_caps(&caps).unwrap();
    let buffer = gst::Buffer::with_size(info.size()).unwrap();
    let sample = gst::Sample::builder().caps(&caps).buffer(&buffer).build();
    let video = rt
        .state
        .calls
        .videos
        .video(crate::call_videos::VideoKey::Person(
            Uuid::from_u128(2),
            kind,
        ))
        .expect("their presenter");
    let destination = video.destination();
    let cpu = destination
        .as_any()
        .downcast_ref::<papo_call::CpuVideoDestination>()
        .expect("a CPU destination");
    let route = cpu.start_route();
    assert!(cpu.offer(route, &sample));
}

/// Polls the window until its poll says something changed, within 5 s (the packer pushes on a
/// thread of its own).
pub(super) fn poll_until_changed(rt: &mut Runtime<Shell>) {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let changed = std::cell::Cell::new(false);
        rt.update(|shell, tx| changed.set(shell.poll_call_videos(0.0, tx)));
        if changed.get() {
            // Past the tile's resize.
            for _ in 0..60 {
                rt.frame(FRAME_S);
            }
            return;
        }
        assert!(Instant::now() < until, "no picture within 5 s");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_picture_arriving_turns_a_square_avatar_tile_into_the_picture_s_shape() {
    let (mut rt, _inbox) = with_camera(true);
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, true));
    let tile = format!("call-tile-{}", Uuid::from_u128(2));
    let [_, _, width, height] = rt.presented(&tile).expect("their tile").0;
    assert!(
        (width - height).abs() < 1.5,
        "no picture yet: square, {width}×{height}"
    );
    // The new presenter itself is a change the window takes in once.
    rt.update(|shell, tx| {
        shell.poll_call_videos(0.0, tx);
    });

    their_frame(&mut rt, 360, 640);
    poll_until_changed(&mut rt);
    let [_, _, width, height] = rt.presented(&tile).expect("their tile").0;
    let aspect = width / height;
    assert!(
        (aspect - 9.0 / 16.0).abs() < 0.02,
        "portrait: {width}×{height}"
    );

    // The same shape again redraws nothing.
    let changed = std::cell::Cell::new(true);
    rt.update(|shell, tx| changed.set(shell.poll_call_videos(0.0, tx)));
    assert!(!changed.get());
}

/// The portal grants access.
fn granted(rt: &mut Runtime<Shell>) {
    rt.update(|shell, tx| {
        let remote = std::os::unix::net::UnixStream::pair().unwrap().0.into();
        shell.camera_access_answered(CameraAccess::Granted(remote), tx);
    });
    rt.frame(FRAME_S);
}

#[test]
fn every_press_made_while_access_is_asked_for_is_done_with_the_answer() {
    let (mut rt, mut inbox) = with_camera(false);
    // Test camera runs here without its settings page, which the poll would stop it for.
    rt.poll = None;
    open_hangout(&mut rt);
    post(&mut rt, call(7, false, false));
    sent(&mut inbox);
    rt.update(|shell, _| shell.start_camera_test());
    click(&mut rt, CAMERA_KEY);
    granted(&mut rt);
    let said_now = said(&mut inbox);
    assert!(
        said_now.contains(&"Camera(true)".to_owned()),
        "{said_now:?}"
    );
    assert!(
        rt.state.camera_test_in_call(),
        "the test runs through the call, not left asking"
    );
}

#[test]
fn join_pressed_before_access_came_leaves_the_next_join_s_camera_off() {
    let (mut rt, mut inbox) = with_camera(false);
    open_hangout(&mut rt);
    click(&mut rt, CAMERA_KEY);
    click(&mut rt, crate::call_stage::JOIN_KEY);
    sent(&mut inbox);
    granted(&mut rt);
    assert!(!rt.state.call.join_camera(), "the wish went with that Join");
}
